use super::{
    move_must_be_posted, note_posted_move, posted_move_stands, ExitRestore, WindowHandle,
    WindowManager, POSTED_MOVE_LIMIT,
};
use crate::dwm::container::Rect;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WINDOW_STYLE,
};

/// A real top-level window that is never shown.
fn hidden_window() -> WindowHandle {
    // SAFETY: a plain window of the test's own, made on this thread and
    // destroyed by the test.
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            windows::core::w!("STATIC"),
            windows::core::w!("gevrek exit animation test window"),
            WINDOW_STYLE::default(),
            0,
            0,
            10,
            10,
            None,
            None,
            None,
            None,
        )
    }
    .expect("create hidden test window");
    WindowHandle(hwnd.0 as isize)
}

#[test]
fn a_window_that_refuses_to_close_gets_its_appearance_back() {
    let mut window_manager = WindowManager::new();
    let survivor = hidden_window();
    let target = Rect::new(40, 50, 300, 200);
    let now = Instant::now();
    let restore = ExitRestore {
        rect: target,
        alpha: 255,
    };
    window_manager
        .close_checks
        .insert(survivor, (now + Duration::from_secs(1), restore));

    // Not due yet: nothing happens.
    window_manager.undo_cancelled_exits(now);
    assert!(window_manager.close_checks.contains_key(&survivor));

    window_manager.undo_cancelled_exits(now + Duration::from_secs(1));
    assert!(window_manager.close_checks.is_empty());
    assert_eq!(window_manager.get_window_rect(survivor).unwrap(), target);

    // SAFETY: the window this test made, destroyed once.
    unsafe {
        let _ = DestroyWindow(HWND(survivor.0 as _));
    }
}

#[test]
fn a_new_window_with_an_entrance_animation_still_reaches_its_tile() {
    use crate::dwm::TransitionScope;
    use crate::settings::{
        AnimationChannelProfile, AnimationCurve, AnimationProfile, WindowTransitionStyle,
    };
    let mut window_manager = WindowManager::new();
    window_manager.set_animation_profile(AnimationProfile {
        enabled: true,
        layout: AnimationChannelProfile::new(true, 40, AnimationCurve::Linear),
        window: AnimationChannelProfile::new(true, 40, AnimationCurve::Linear),
        window_enter_style: WindowTransitionStyle::Scale,
        ..AnimationProfile::default()
    });
    let window = hidden_window();
    let tile = Rect::new(12, 12, 600, 400);

    // Adoption tiles the window (animated), then its entrance starts.
    window_manager
        .apply_animated_rectangles(&[(window, tile)], TransitionScope::Layout)
        .unwrap();
    assert!(window_manager
        .start_configured_window_enter(window)
        .unwrap());
    let deadline = Instant::now() + Duration::from_secs(2);
    while window_manager.active_animation_count() > 0 && Instant::now() < deadline {
        window_manager.tick_runtime_animations().unwrap();
        std::thread::sleep(Duration::from_millis(5));
    }

    assert_eq!(window_manager.get_window_rect(window).unwrap(), tile);
    // SAFETY: the window this test made, destroyed once.
    unsafe {
        let _ = DestroyWindow(HWND(window.0 as _));
    }
}

/// A shown window, far beyond every display (shown, but seen nowhere).
fn shown_window_out_of_sight() -> WindowHandle {
    use windows::Win32::UI::WindowsAndMessaging::{
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP, WS_VISIBLE,
    };
    // SAFETY: a plain window of the test's own, made on this thread and
    // destroyed by the test.
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            windows::core::w!("STATIC"),
            windows::core::w!("gevrek stand-in test window"),
            WS_POPUP | WS_VISIBLE,
            -30000,
            -30000,
            200,
            150,
            None,
            None,
            None,
            None,
        )
    }
    .expect("create shown test window");
    WindowHandle(hwnd.0 as isize)
}

fn layered_alpha(window: WindowHandle) -> Option<u8> {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetLayeredWindowAttributes, GetWindowLongW, GWL_EXSTYLE, LAYERED_WINDOW_ATTRIBUTES_FLAGS,
        WS_EX_LAYERED,
    };
    let mut alpha = 0u8;
    let mut flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS(0);
    // SAFETY: plain calls on a window this test made.
    unsafe {
        let layered = GetWindowLongW(HWND(window.0 as _), GWL_EXSTYLE) & WS_EX_LAYERED.0 as i32;
        if layered == 0 {
            return None;
        }
        GetLayeredWindowAttributes(
            HWND(window.0 as _),
            None,
            Some(&mut alpha),
            Some(&mut flags),
        )
        .ok()?;
    }
    Some(alpha)
}

fn scale_entrance_profile() -> crate::settings::AnimationProfile {
    use crate::settings::{
        AnimationChannelProfile, AnimationCurve, AnimationProfile, WindowTransitionStyle,
    };
    AnimationProfile {
        enabled: true,
        layout: AnimationChannelProfile::new(true, 60, AnimationCurve::Linear),
        // (Long enough that a test finds it under way on a machine
        // that is busy with the other tests.)
        window: AnimationChannelProfile::new(true, 400, AnimationCurve::Linear),
        window_enter_style: WindowTransitionStyle::Scale,
        ..AnimationProfile::default()
    }
}

fn run_animations_out(window_manager: &mut WindowManager) {
    let deadline = Instant::now() + Duration::from_secs(2);
    while window_manager.active_animation_count() > 0 && Instant::now() < deadline {
        window_manager.tick_runtime_animations().unwrap();
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_window_that_comes_in_stays_in_its_place_while_its_picture_grows() {
    let mut window_manager = WindowManager::new();
    window_manager.set_animation_profile(scale_entrance_profile());
    let window = shown_window_out_of_sight();
    let tile = Rect::new(-30000, -30000, 600, 400);
    window_manager.batch_move_resize(&[(window, tile)]).unwrap();

    assert!(window_manager
        .start_configured_window_enter(window)
        .unwrap());
    assert!(window_manager.stand_ins.has(window));
    // The window is in its place at once, at its size, and unseen.
    assert_eq!(window_manager.get_window_rect(window).unwrap(), tile);
    assert_eq!(layered_alpha(window), Some(0));
    assert_eq!(window_manager.window_alpha(window), 255);

    std::thread::sleep(Duration::from_millis(10));
    window_manager.tick_runtime_animations().unwrap();
    // Midway it has not been moved or sized: only its picture has.
    assert_eq!(window_manager.get_window_rect(window).unwrap(), tile);
    let picture = window_manager.stand_ins.rect(window).unwrap();
    assert!(picture.width < tile.width && picture.height < tile.height);

    // A strength asked for meanwhile is the window's once it is there.
    window_manager.set_window_alpha(window, 200).unwrap();
    assert_eq!(layered_alpha(window), Some(0));

    run_animations_out(&mut window_manager);
    assert!(!window_manager.stand_ins.has(window));
    assert_eq!(window_manager.stand_ins.count(), 0);
    assert_eq!(window_manager.get_window_rect(window).unwrap(), tile);
    assert_eq!(layered_alpha(window), Some(200));
    // SAFETY: the window this test made, destroyed once.
    unsafe {
        let _ = DestroyWindow(HWND(window.0 as _));
    }
}

/// What was posted to this thread's windows is carried out (a window
/// hidden by a message is hidden once it has had the message).
fn messages_are_heard() {
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE,
    };
    let mut message = MSG::default();
    // SAFETY: the messages of this thread, which the test's own windows
    // are of.
    unsafe {
        while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

fn workspace_slide_profile(pictures: bool, rest: bool) -> crate::settings::AnimationProfile {
    use crate::settings::{
        AnimationChannelProfile, AnimationCurve, AnimationProfile, WorkspaceTransitionStyle,
    };
    AnimationProfile {
        enabled: true,
        workspace: AnimationChannelProfile::new(true, 400, AnimationCurve::Linear),
        workspace_style: WorkspaceTransitionStyle::Slide,
        workspace_slides_as_pictures: pictures,
        workspace_slides_without_shadows: rest,
        ..AnimationProfile::default()
    }
}

fn is_shown(window: WindowHandle) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::IsWindowVisible;
    // SAFETY: plain calls on a window this test made.
    unsafe { IsWindowVisible(HWND(window.0 as _)).as_bool() }
}

/// A shown window of the test's own (a program's own window, as only
/// such a one has a border), far off every display, with its first
/// border; and where it is.
fn bordered_test_window(window_manager: &mut WindowManager) -> (WindowHandle, Rect) {
    let window = {
        use windows::Win32::UI::WindowsAndMessaging::{
            WS_EX_APPWINDOW, WS_EX_TOOLWINDOW, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
        };
        // SAFETY: a plain window of the test's own, made on this thread
        // and destroyed by the test.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_APPWINDOW,
                windows::core::w!("STATIC"),
                windows::core::w!("gevrek border test window"),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                -30000,
                -30000,
                600,
                400,
                None,
                None,
                None,
                None,
            )
        }
        .expect("create shown test window");
        WindowHandle(hwnd.0 as isize)
    };
    let home = Rect::new(-30000, -30000, 600, 400);
    window_manager.batch_move_resize(&[(window, home)]).unwrap();
    let look = gevrek_engine::workspace::BorderLook {
        enabled: true,
        width: 4,
        offset: 0,
        style: gevrek_model::graph::BorderStyle::Square,
        active_color: (64, 224, 208),
        inactive_color: (128, 128, 128),
        active_alpha: 255,
        inactive_alpha: 255,
        floating: false,
    };
    window_manager
        .decorate_window_at(window, home, &look, false)
        .unwrap();
    (window, home)
}

/// Cloak a window of the test's own, or uncloak it: nothing of it is
/// drawn meanwhile. (The test's windows are far off every display,
/// where Windows keeps nothing of them to be drawn: they count as
/// drawn but for this.)
fn cloak(window: WindowHandle, cloaked: bool) {
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWINDOWATTRIBUTE};
    let value: u32 = cloaked.into();
    // SAFETY: a window this test made; the number is ours.
    unsafe {
        DwmSetWindowAttribute(
            HWND(window.0 as _),
            DWMWINDOWATTRIBUTE(13), // DWMWA_CLOAK
            &value as *const _ as *const _,
            std::mem::size_of::<u32>() as u32,
        )
    }
    .expect("cloak the test's window");
}

/// A first border is not seen while its window is still to be drawn,
/// whoever places it meanwhile, and is seen once the window is drawn
/// and stays where it is.
fn border_is_seen_once_drawn(window_manager: &mut WindowManager, border: WindowHandle) {
    assert!(!is_shown(border), "no border around a window not drawn");
    let window = border_target(window_manager, border);
    cloak(window, true);
    for _ in 0..3 {
        window_manager.tick_runtime_animations().unwrap();
    }
    let _ = window_manager.update_border_position(window);
    assert!(!is_shown(border), "no border around a window not drawn");
    cloak(window, false);
    messages_are_heard();
    for _ in 0..3 {
        window_manager.tick_runtime_animations().unwrap();
    }
    assert!(is_shown(border), "the border is there with its window");
    assert!(window_manager.first_paint.is_empty());
}

fn border_target(window_manager: &WindowManager, border: WindowHandle) -> WindowHandle {
    *window_manager
        .border_windows
        .iter()
        .find(|(_, info)| info.border_hwnd == border)
        .expect("a border of the window manager's")
        .0
}

/// A window that is not drawn in time has its border all the same.
#[test]
fn a_window_not_drawn_in_time_has_its_border_all_the_same() {
    let _alone = crate::runtime::test_support::alone_with_the_journal();
    let mut window_manager = WindowManager::new();
    window_manager.set_animation_profile(workspace_slide_profile(false, false));
    let (window, _) = bordered_test_window(&mut window_manager);
    let border = window_manager.border_windows[&window].border_hwnd;
    // (Cloaked, the window is never drawn.)
    cloak(window, true);
    window_manager.tick_runtime_animations().unwrap();
    window_manager.tick_runtime_animations().unwrap();
    assert!(!is_shown(border));
    assert_eq!(
        window_manager.active_animation_count(),
        1,
        "the loop comes round"
    );
    std::thread::sleep(super::FIRST_PAINT_LONGEST);
    window_manager.tick_runtime_animations().unwrap();
    assert!(is_shown(border));
    assert!(window_manager.first_paint.is_empty());

    let _ = window_manager.remove_border(window);
    // SAFETY: the window this test made, destroyed once.
    unsafe {
        let _ = DestroyWindow(HWND(window.0 as _));
    }
}

/// A border made again for a window that had one is seen at once: only
/// the first one waits for its window to be drawn.
#[test]
fn only_a_first_border_waits_for_its_window() {
    let _alone = crate::runtime::test_support::alone_with_the_journal();
    let mut window_manager = WindowManager::new();
    window_manager.set_animation_profile(workspace_slide_profile(false, false));
    let (window, home) = bordered_test_window(&mut window_manager);
    let border = window_manager.border_windows[&window].border_hwnd;
    border_is_seen_once_drawn(&mut window_manager, border);
    let look = gevrek_engine::workspace::BorderLook {
        enabled: true,
        width: 6,
        offset: 0,
        style: gevrek_model::graph::BorderStyle::Square,
        active_color: (64, 224, 208),
        inactive_color: (128, 128, 128),
        active_alpha: 255,
        inactive_alpha: 255,
        floating: false,
    };
    window_manager
        .decorate_window_at(window, home, &look, true)
        .unwrap();
    let again = window_manager.border_windows[&window].border_hwnd;
    assert!(is_shown(again));
    assert!(window_manager.first_paint.is_empty());

    let _ = window_manager.remove_border(window);
    // SAFETY: the window this test made, destroyed once.
    unsafe {
        let _ = DestroyWindow(HWND(window.0 as _));
    }
}

/// A window that was moved behind gevrek's back while it was hidden
/// (by a move its program got to late: one sent by post, which Windows
/// carries out after every move sent the plain way since) is where it
/// belongs when it is shown again, and that is where gevrek says it
/// is meanwhile. (It was shown where its workspace's way in began,
/// beside the display: on a workspace whose windows float, gone.)
#[test]
fn a_hidden_window_is_shown_again_where_it_belongs() {
    let _alone = crate::runtime::test_support::alone_with_the_journal();
    use gevrek_engine::contract::WindowQueries;
    use windows::Win32::UI::WindowsAndMessaging::{
        DestroyWindow, SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER,
    };
    let mut window_manager = WindowManager::new();
    let window = shown_window_out_of_sight();
    let hwnd = HWND(window.0 as _);
    let home = Rect::new(-30000, -30000, 600, 400);
    let astray = Rect::new(-27000, -30000, 600, 400);
    window_manager.batch_move_resize(&[(window, home)]).unwrap();
    assert_eq!(window_manager.hidden_place(window), None);

    window_manager.hide_window(window).unwrap();
    messages_are_heard();
    assert!(!is_shown(window));
    // SAFETY: plain calls on a window this test made.
    unsafe {
        SetWindowPos(
            hwnd,
            None,
            astray.x,
            astray.y,
            astray.width,
            astray.height,
            SWP_NOZORDER | SWP_NOACTIVATE,
        )
        .unwrap();
    }
    assert_eq!(window_manager.get_window_rect(window).unwrap(), astray);
    assert_eq!(window_manager.hidden_place(window), Some(home));
    assert_eq!(WindowQueries::rect(&window_manager, window).unwrap(), home);
    // Hidden a second time, it still belongs where it did.
    window_manager.hide_window(window).unwrap();
    assert_eq!(window_manager.hidden_place(window), Some(home));

    window_manager.show_window(window).unwrap();
    messages_are_heard();
    assert!(is_shown(window));
    assert_eq!(window_manager.get_window_rect(window).unwrap(), home);
    assert_eq!(window_manager.hidden_place(window), None);

    // Where gevrek puts a hidden window is where it belongs from then
    // on (a tile it is given while its workspace is away).
    let tile = Rect::new(-29000, -29000, 500, 300);
    window_manager.hide_window(window).unwrap();
    messages_are_heard();
    window_manager
        .move_and_resize_window(window, tile.x, tile.y, tile.width, tile.height)
        .unwrap();
    assert_eq!(window_manager.hidden_place(window), Some(tile));
    window_manager.show_window(window).unwrap();
    messages_are_heard();
    assert_eq!(window_manager.get_window_rect(window).unwrap(), tile);
    // SAFETY: the window this test made, destroyed once.
    unsafe {
        let _ = DestroyWindow(hwnd);
    }
}

/// Let what is on its way arrive.
fn motions_are_over(window_manager: &mut WindowManager) {
    let deadline = Instant::now() + Duration::from_secs(2);
    while window_manager.active_animation_count() > 0 && Instant::now() < deadline {
        window_manager.tick_runtime_animations().unwrap();
        std::thread::sleep(Duration::from_millis(5));
    }
    messages_are_heard();
}

/// A window gevrek maximized fills the room it is given and follows
/// when the room changes; a place it is given meanwhile (its tile, by
/// a layout) is not where it is put but where it goes back to; hidden
/// and shown with its workspace it fills its room still.
#[test]
fn a_window_gevrek_maximized_fills_its_room_and_goes_back() {
    let _alone = crate::runtime::test_support::alone_with_the_journal();
    use crate::dwm::TransitionScope;
    use windows::Win32::UI::WindowsAndMessaging::DestroyWindow;
    let mut window_manager = WindowManager::new();
    let window = shown_window_out_of_sight();
    let home = Rect::new(-30000, -30000, 600, 400);
    window_manager.batch_move_resize(&[(window, home)]).unwrap();
    assert!(!window_manager.is_window_maximized(window));
    assert!(!window_manager.fill(window, home), "not one to fill");

    let room = Rect::new(-30000, -30000, 900, 700);
    window_manager.maximize_window(window).unwrap();
    assert!(window_manager.is_window_maximized(window));
    assert_eq!(window_manager.maximized_windows(), [window]);
    assert!(window_manager.fill(window, room));
    motions_are_over(&mut window_manager);
    assert_eq!(window_manager.get_window_rect(window).unwrap(), room);
    assert!(!window_manager.fill(window, room), "it has its room");
    // (The hooks know how large it is when it is dragged out.)
    assert!(crate::windows_key::knows_maximized(window.0));

    // A layout gives it its tile, by each of the ways windows are
    // placed: it stays, and its border is around it, not the tile.
    let tile = Rect::new(-29500, -29800, 500, 300);
    window_manager
        .apply_animated_rectangles(&[(window, tile)], TransitionScope::Layout)
        .unwrap();
    window_manager
        .move_and_resize_window(window, tile.x, tile.y, tile.width, tile.height)
        .unwrap();
    window_manager.batch_move_resize(&[(window, tile)]).unwrap();
    motions_are_over(&mut window_manager);
    assert_eq!(window_manager.get_window_rect(window).unwrap(), room);
    assert_eq!(window_manager.place_while_maximized(window), Some(room));

    // Away with its workspace and back.
    window_manager.hide_window(window).unwrap();
    messages_are_heard();
    window_manager
        .apply_animated_rectangles(&[(window, tile)], TransitionScope::Layout)
        .unwrap();
    window_manager.show_window(window).unwrap();
    motions_are_over(&mut window_manager);
    assert_eq!(window_manager.get_window_rect(window).unwrap(), room);

    // The panel comes: the room is smaller.
    let less = Rect::new(-30000, -29960, 900, 660);
    assert!(window_manager.fill(window, less));
    motions_are_over(&mut window_manager);
    assert_eq!(window_manager.get_window_rect(window).unwrap(), less);

    // Maximized no longer: it is in its tile.
    window_manager.unmaximize_window(window).unwrap();
    motions_are_over(&mut window_manager);
    assert!(!window_manager.is_window_maximized(window));
    assert_eq!(window_manager.get_window_rect(window).unwrap(), tile);
    assert!(!crate::windows_key::knows_maximized(window.0));
    assert_eq!(window_manager.place_while_maximized(window), None);

    // Dragged while it is maximized, it is let go of where it is.
    window_manager.maximize_window(window).unwrap();
    assert!(window_manager.fill(window, room));
    motions_are_over(&mut window_manager);
    window_manager.apply_window_event(&crate::dwm::WindowEvent::DragStarted(window));
    assert!(!window_manager.is_window_maximized(window));
    motions_are_over(&mut window_manager);
    assert_eq!(window_manager.get_window_rect(window).unwrap(), room);
    // (And is a window to place again.)
    window_manager
        .move_and_resize_window(window, home.x, home.y, home.width, home.height)
        .unwrap();
    messages_are_heard();
    assert_eq!(window_manager.get_window_rect(window).unwrap(), home);
    // (Windows had not maximized it: there is nothing to take back.)
    assert_eq!(window_manager.own_maximize_taken_back(window, true), None);
    // SAFETY: the window this test made, destroyed once.
    unsafe {
        let _ = DestroyWindow(HWND(window.0 as _));
    }
}

/// A plain window with a title bar, on the display and not seen there
/// (cloaked), without the keyboard.
fn titled_window_not_seen(place: Rect) -> WindowHandle {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, WS_EX_NOACTIVATE, WS_OVERLAPPEDWINDOW,
    };
    // SAFETY: a window of a class of the system's, made and destroyed
    // by the test.
    let window = unsafe {
        WindowHandle::from_hwnd(
            CreateWindowExW(
                WS_EX_NOACTIVATE,
                windows::core::w!("Static"),
                windows::core::w!("gevrek test"),
                WS_OVERLAPPEDWINDOW,
                place.x,
                place.y,
                place.width,
                place.height,
                None,
                None,
                None,
                None,
            )
            .unwrap(),
        )
    };
    cloak(window, true);
    // SAFETY: a plain call on the window made above.
    unsafe {
        let _ = ShowWindow(window.to_hwnd(), SW_SHOWNA);
    }
    window
}

/// A window Windows maximized that is to be maximized as gevrek does
/// it stays as large as it is until it has its room, and still goes
/// back to where it was before; one that is not is small again.
#[test]
fn a_window_taken_out_of_the_systems_maximizing_is_not_small_in_between() {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::DestroyWindow;
    let mut window_manager = WindowManager::new();
    let window = titled_window_not_seen(Rect::new(120, 90, 600, 400));
    let hwnd = window.to_hwnd();
    let home = window_manager.get_window_rect(window).unwrap();
    let maximize = || {
        // SAFETY: a plain call on the window made above.
        unsafe {
            let _ = ShowWindow(hwnd, SW_MAXIMIZE);
            assert!(IsZoomed(hwnd).as_bool());
        }
    };
    maximize();
    let large = window_manager.get_window_rect(window).unwrap();
    assert!(large.width > home.width && large.height > home.height);

    assert_eq!(
        window_manager.own_maximize_taken_back(window, true),
        Some(true)
    );
    // SAFETY: a plain question.
    assert!(!unsafe { IsZoomed(hwnd) }.as_bool());
    let between = window_manager.get_window_rect(window).unwrap();
    assert!(
        (large.width - between.width).abs() <= 40 && (large.height - between.height).abs() <= 40,
        "{large:?}, then {between:?}"
    );
    window_manager.maximize_window(window).unwrap();
    let room = Rect::new(large.x, large.y + 40, large.width, large.height - 40);
    assert!(window_manager.fill(window, room));
    motions_are_over(&mut window_manager);
    window_manager.unmaximize_window(window).unwrap();
    motions_are_over(&mut window_manager);
    assert_eq!(window_manager.get_window_rect(window).unwrap(), home);

    // (Its program opened it so: it is as it was at once.)
    maximize();
    assert_eq!(
        window_manager.own_maximize_taken_back(window, false),
        Some(true)
    );
    assert_eq!(window_manager.get_window_rect(window).unwrap(), home);
    // SAFETY: the window this test made, destroyed once.
    unsafe {
        let _ = DestroyWindow(hwnd);
    }
}

/// A window that faded out with its workspace is not solid again
/// before it is hidden.
#[test]
fn a_window_that_faded_out_stays_unseen_until_it_is_hidden() {
    use super::*;
    let _alone = crate::runtime::test_support::alone_with_the_journal();
    use windows::Win32::UI::WindowsAndMessaging::DestroyWindow;
    let mut window_manager = WindowManager::new();
    let window = shown_window_out_of_sight();
    let home = window_manager.get_window_rect(window).unwrap();
    window_manager.set_window_alpha(window, 0).unwrap();
    let now = Instant::now();
    window_manager
        .going_out
        .leaving
        .insert(window, (home, Some(200), now));

    // Asked to hide, and its program has not got to it.
    window_manager.finish_going_out(now);
    window_manager.solid_once_hidden(now);
    assert!(is_shown(window));
    assert_eq!(layered_alpha(window), Some(0));
    // (What it is asked to be meanwhile, it is afterwards.)
    window_manager.set_window_alpha(window, 180).unwrap();
    assert_eq!(layered_alpha(window), Some(0));

    messages_are_heard();
    assert!(!is_shown(window));
    window_manager.solid_once_hidden(now);
    assert_eq!(layered_alpha(window), Some(180));
    // SAFETY: the window this test made, destroyed once.
    unsafe {
        let _ = DestroyWindow(window.to_hwnd());
    }
}

/// A window cut at its display's edge goes without the system's frame
/// whatever is asked of its shadow meanwhile, and has what was asked
/// once it is whole.
#[test]
fn a_cut_windows_frame_stays_away_and_its_shadow_is_kept_for_later() {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::DestroyWindow;
    let drawn = |window: WindowHandle| {
        let mut drawn = windows::core::BOOL(0);
        // SAFETY: a plain question; the answer is ours, of the size told.
        unsafe {
            DwmGetWindowAttribute(
                window.to_hwnd(),
                DWMWINDOWATTRIBUTE(1), // DWMWA_NCRENDERING_ENABLED
                &mut drawn as *mut _ as *mut _,
                std::mem::size_of_val(&drawn) as u32,
            )
            .unwrap();
        }
        drawn.as_bool()
    };
    let mut window_manager = WindowManager::new();
    let window = titled_window_not_seen(Rect::new(120, 90, 600, 400));
    assert!(drawn(window));
    let half = [(window, (0, 0, 400, 2000))];
    window_manager.cut_at_displays(&half);
    assert!(!drawn(window), "cut, without the system's frame");

    window_manager
        .set_window_shadow_policy(window, ShadowPolicy::Default)
        .unwrap();
    assert!(!drawn(window), "the configuration was read again");
    window_manager
        .set_window_shadow_policy(window, ShadowPolicy::Disabled)
        .unwrap();
    window_manager.cut_at_displays(&[]);
    assert!(!drawn(window), "whole, and without a shadow as asked");
    window_manager
        .set_window_shadow_policy(window, ShadowPolicy::Default)
        .unwrap();
    assert!(drawn(window));
    // SAFETY: the window this test made, destroyed once.
    unsafe {
        let _ = DestroyWindow(window.to_hwnd());
    }
}

/// What is around a window ends where its display does, too: the border,
/// and the glow with the border's gradient, which is a window of its own.
#[test]
fn what_is_around_a_window_ends_at_its_displays_edge() {
    use super::out_of_sight::{rect_of, shape_box};
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::DestroyWindow;
    let mut window_manager = WindowManager::new();
    let mut effects = gevrek_model::settings::WindowEffectsProfile::default();
    effects.glow.enabled = true;
    effects.gradient.enabled = true;
    effects.tint.enabled = true;
    effects.tint.inactive_opacity = 70;
    window_manager.set_window_effects(effects);
    let (window, _) = bordered_test_window(&mut window_manager);
    let border = window_manager.border_windows[&window].border_hwnd;
    border_is_seen_once_drawn(&mut window_manager, border);
    window_manager.sync_effects(window);
    let around = window_manager.around(window);
    assert_eq!(around.len(), 3, "a border, a glow and a tint");
    // Whether each has its own shape: the glow none, the others one that
    // goes as far as they do.
    let whole = || {
        around.iter().all(|hwnd| {
            let (left, top, right, bottom) = rect_of(*hwnd).unwrap();
            shape_box(*hwnd).is_none_or(|(x, y, to_x, to_y)| {
                (x, y) == (0, 0)
                    && (to_x - (right - left)).abs() <= 1
                    && (to_y - (bottom - top)).abs() <= 1
            })
        })
    };
    assert!(whole());

    // The display ends in the middle of the window.
    let from = (-31000, -31000);
    let half = (from.0, from.1, -29700, -28000);
    let ends = |manager: &WindowManager, display: Place| {
        manager.cut_at_displays(&[(window, display)]);
        for hwnd in &around {
            let place = rect_of(*hwnd).unwrap();
            let wanted = part_on_display(place, display);
            assert!(wanted.is_some(), "{place:?}");
            assert_eq!(shape_box(*hwnd), wanted, "{place:?}");
        }
    };
    ends(&window_manager, half);
    // Coloured anew (the keyboard came to it), and cut again.
    window_manager
        .apply_border_visual(window, (10, 20, 30), 255)
        .unwrap();
    ends(&window_manager, half);
    // Whole again, each has the shape it had.
    window_manager.cut_at_displays(&[]);
    assert!(whole());
    assert!(window_manager.trimmed.borrow().is_empty());

    // The window lies on its display, and only its glow reaches past.
    let glow = rect_of(around[1]).unwrap();
    let (_, _, right, _) = rect_of(window.to_hwnd()).unwrap();
    assert!(glow.2 > right);
    let flush = (from.0, from.1, right, -28000);
    window_manager.cut_at_displays(&[(window, flush)]);
    assert!(window_manager.cut.borrow().is_empty());
    let wanted = part_on_display(glow, flush);
    assert_eq!(shape_box(around[1]), wanted);
    window_manager.remove_border(window).unwrap();
    // SAFETY: the window this test made, destroyed once.
    unsafe {
        let _ = DestroyWindow(window.to_hwnd());
    }
}

/// A border is cut with the step that places it, and not only at the next
/// look at all windows: it was seen on the display beside until then.
#[test]
fn a_border_is_cut_as_it_is_placed() {
    use super::out_of_sight::{rect_of, shape_box};
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::DestroyWindow;
    let mut window_manager = WindowManager::new();
    let mut effects = gevrek_model::settings::WindowEffectsProfile::default();
    effects.glow.enabled = true;
    window_manager.set_window_effects(effects);
    let (window, home) = bordered_test_window(&mut window_manager);
    let border = window_manager.border_windows[&window].border_hwnd;
    border_is_seen_once_drawn(&mut window_manager, border);
    let display = (-31000, -31000, -29200, -28000);
    window_manager.cut_at_displays(&[(window, display)]);
    let ends = |manager: &WindowManager| {
        for hwnd in manager.around(window) {
            let wanted = part_on_display(rect_of(hwnd).unwrap(), display);
            assert!(wanted.is_some());
            assert_eq!(shape_box(hwnd), wanted);
        }
    };
    // Placed by itself, as large as before and larger.
    for (x, width) in [(300, 600), (500, 600), (400, 900)] {
        window_manager
            .update_border_position_explicit(window, home.x + x, home.y, width, 400)
            .unwrap();
        ends(&window_manager);
    }
    // Before a move, for where it goes.
    let border = border.to_hwnd();
    let (left, top, right, bottom) = rect_of(border).unwrap();
    window_manager.trim_before_it_moves(window, border, (left + 90, top));
    let there = (left + 90, top, right + 90, bottom);
    assert_eq!(shape_box(border), part_on_display(there, display));
    window_manager.remove_border(window).unwrap();
    // SAFETY: the window this test made, destroyed once.
    unsafe {
        let _ = DestroyWindow(window.to_hwnd());
    }
}

/// Nothing of a cut window's border is on the display past the edge:
/// not as it is cut, coloured anew, moved or made larger. (Needs a display
/// somebody could look at: run it with `--ignored`.)
#[test]
#[ignore = "looks at the display"]
fn the_display_shows_nothing_of_a_border_past_the_edge() {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::{
        DestroyWindow, HWND_TOPMOST, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
    };
    // SAFETY: a plain window of the test's own, destroyed at its end.
    let behind = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            windows::core::w!("STATIC"),
            windows::core::w!(""),
            WS_POPUP | WS_VISIBLE,
            40,
            40,
            1200,
            560,
            None,
            None,
            None,
            None,
        )
    }
    .unwrap();
    let mut window_manager = WindowManager::new();
    let mut effects = gevrek_model::settings::WindowEffectsProfile::default();
    effects.glow.enabled = true;
    window_manager.set_window_effects(effects);
    let (window, _) = bordered_test_window(&mut window_manager);
    let border = window_manager.border_windows[&window].border_hwnd;
    border_is_seen_once_drawn(&mut window_manager, border);
    const EDGE: i32 = 500;
    let display = (0, 0, EDGE, 2000);
    let at = Rect::new(120, 100, 600, 400);
    // SAFETY: the window this test made.
    unsafe {
        SetWindowPos(
            window.to_hwnd(),
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )
        .unwrap();
    }
    window_manager.batch_move_resize(&[(window, at)]).unwrap();
    window_manager
        .apply_border_visual(window, (255, 0, 255), 255)
        .unwrap();
    assert!(
        magenta_seen(EDGE, 1200) > 0,
        "whole, the border is seen there"
    );
    let mut wrong = Vec::new();
    let mut look = |what: &str| {
        let (on, past) = (magenta_seen(60, EDGE), magenta_seen(EDGE, 1200));
        println!("{what}: {on} on its display, {past} past the edge");
        if on == 0 || past > 0 {
            wrong.push(what.to_string());
        }
    };
    window_manager.cut_at_displays(&[(window, display)]);
    look("cut");
    window_manager
        .apply_border_visual(window, (240, 0, 250), 255)
        .unwrap();
    look("coloured anew");
    for (what, x, width) in [
        ("moved out", 260, 600),
        ("moved in", 160, 600),
        ("larger", 160, 800),
    ] {
        let to = Rect::new(x, 100, width, 400);
        window_manager.batch_move_resize(&[(window, to)]).unwrap();
        window_manager
            .update_border_position_explicit(window, x, 100, width, 400)
            .unwrap();
        look(what);
    }
    let _ = window_manager.hide_border(window);
    window_manager.show_border(window).unwrap();
    look("hidden and shown");
    window_manager.cut_at_displays(&[(window, display)]);
    look("looked at again");
    window_manager.remove_border(window).unwrap();
    // SAFETY: the windows this test made, each destroyed once.
    unsafe {
        let _ = DestroyWindow(window.to_hwnd());
        let _ = DestroyWindow(behind);
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// Not a test of its own: the window of another program, for the test below,
/// which runs this in a process beside it and ends that.
#[test]
#[ignore = "a window for another test"]
fn a_window_of_another_program() {
    use super::out_of_sight::give_corners;
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::{
        RegisterClassW, HWND_TOPMOST, NCCALCSIZE_PARAMS, WM_NCCALCSIZE, WNDCLASSW,
        WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
    };
    /// All of the window is the program's own.
    unsafe extern "system" fn all_own(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_NCCALCSIZE && wparam.0 != 0 {
            return LRESULT(0);
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
    /// The edges at the sides and below are the system's.
    unsafe extern "system" fn own_title(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_NCCALCSIZE && wparam.0 != 0 {
            let sizes = lparam.0 as *mut NCCALCSIZE_PARAMS;
            let top = (*sizes).rgrc[0].top;
            DefWindowProcW(hwnd, msg, wparam, lparam);
            (*sizes).rgrc[0].top = top;
            return LRESULT(0);
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmExtendFrameIntoClientArea(hwnd: HWND, margins: &[i32; 4]) -> i32;
    }
    let Ok(kind) = std::env::var("GEVREK_TEST_WINDOW") else {
        return;
    };
    // SAFETY: a window of this process's own, which goes with it.
    unsafe {
        let class = windows::core::w!("Gevrek_OtherProgramTest");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(if kind == "all" { all_own } else { own_title }),
            lpszClassName: class,
            // (The colour that is looked for.)
            hbrBackground: CreateSolidBrush(COLORREF(0x00ff_00ff)),
            ..Default::default()
        });
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            class,
            windows::core::w!(""),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            120,
            100,
            600,
            400,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        if kind == "all" {
            // (As such programs do, for the system's shadow.)
            // (Left, right, top, bottom.)
            let margins = [0i32, 0, 1, 0];
            assert_eq!(DwmExtendFrameIntoClientArea(hwnd, &margins), 0);
        }
        // (The outline in a colour that nothing else there has.)
        let colour = 0x00ff_00ffu32;
        DwmSetWindowAttribute(
            hwnd,
            DWMWINDOWATTRIBUTE(34), // DWMWA_BORDER_COLOR
            &colour as *const _ as *const _,
            4,
        )
        .unwrap();
        give_corners(hwnd, WindowCorner::Round as i32);
        SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            120,
            100,
            600,
            400,
            SWP_NOACTIVATE | SWP_FRAMECHANGED,
        )
        .unwrap();
        println!("\nwindow {}", hwnd.0 as isize);
    }
    let until = Instant::now() + Duration::from_secs(20);
    while Instant::now() < until {
        messages_are_heard();
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The system's outline around a program's window ends at the display's
/// edge with it, whether the program draws all of itself or has its edges
/// from the system, and it has its corners back once it is whole. The
/// window has to be another process's: of one of its own the system stops
/// drawing the outline by itself. (Needs a display somebody could look at:
/// run it with `--ignored`.)
#[test]
#[ignore = "looks at the display"]
fn the_display_shows_nothing_of_the_systems_outline_past_the_edge() {
    use super::out_of_sight::corners_asked;
    use super::*;
    for kind in ["all", "edges"] {
        let _sheet = Sheet::laid();
        let (mut program, window) = another_program(kind);
        let hwnd = window.to_hwnd();
        let past = || {
            std::thread::sleep(Duration::from_millis(150));
            magenta_seen(500, 1200)
        };
        let mut seen = vec![("whole", past())];
        let display = (0, 0, 500, 2000);
        let mut window_manager = WindowManager::new();
        window_manager.cut_at_displays(&[(window, display)]);
        seen.push(("cut", past()));
        // A rule or the configuration asks for corners and for the frame
        // meanwhile.
        let small = WindowCorner::RoundSmall;
        window_manager
            .set_window_corner_preference(window, small)
            .unwrap();
        window_manager
            .set_window_shadow_policy(window, ShadowPolicy::Enabled)
            .unwrap();
        window_manager.cut_at_displays(&[(window, display)]);
        seen.push(("asked for corners", past()));
        // It moves.
        // SAFETY: the other program's window, which is there.
        unsafe {
            SetWindowPos(
                hwnd,
                None,
                160,
                100,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            )
            .unwrap();
        }
        window_manager.cut_at_displays(&[(window, display)]);
        seen.push(("moved", past()));
        window_manager.cut_at_displays(&[]);
        let corners = corners_asked(hwnd);
        program.kill().unwrap();
        program.wait().unwrap();
        println!("{kind}: {seen:?}");
        assert!(seen[0].1 > 0, "{kind}: whole, the outline is seen");
        for (when, count) in &seen[1..] {
            assert_eq!(*count, 0, "{kind}: {when}");
        }
        assert_eq!(corners, small as i32);
    }
}

/// Another program's window that is cut, hidden, shown and cut again, and
/// made whole for its picture in between, stays cut: the system gives one
/// whose frame comes and goes a shape of its own, a moment later.
#[test]
#[ignore = "looks at the display"]
fn a_window_that_comes_back_stays_cut() {
    use super::out_of_sight::shape_box;
    use super::*;
    for kind in ["all", "edges"] {
        let _sheet = Sheet::laid();
        let (mut program, window) = another_program(kind);
        let hwnd = window.to_hwnd();
        let display = [(window, (0, 0, 500, 2000))];
        let passes = |window_manager: &mut WindowManager| {
            for _ in 0..12 {
                window_manager.cut_at_displays(&display);
                std::thread::sleep(Duration::from_millis(15));
            }
        };
        let mut window_manager = WindowManager::new();
        passes(&mut window_manager);
        let cut = shape_box(hwnd);
        let mut seen = Vec::new();
        for _ in 0..4 {
            // Out of view, and back.
            window_manager.hide_window(window).unwrap();
            std::thread::sleep(Duration::from_millis(100));
            window_manager.cut_at_displays(&[]);
            window_manager.show_window(window).unwrap();
            passes(&mut window_manager);
            seen.push((shape_box(hwnd) == cut, magenta_seen(500, 1200)));
            // Whole for its picture, and back.
            window_manager.whole_for_now(window);
            assert_eq!(shape_box(hwnd), None);
            window_manager.cut_before_it_is_seen(window);
            passes(&mut window_manager);
            seen.push((shape_box(hwnd) == cut, magenta_seen(500, 1200)));
            // Its shape is taken from it.
            // SAFETY: the other program's window, which is there.
            unsafe { SetWindowRgn(hwnd, Some(HRGN::default()), true) };
            passes(&mut window_manager);
            seen.push((shape_box(hwnd) == cut, magenta_seen(500, 1200)));
        }
        window_manager.give_back_cut_windows();
        let left = window_manager.no_outline.borrow().len();
        program.kill().unwrap();
        program.wait().unwrap();
        super::super::hidden_journal::record_shown(window);
        println!("{kind}: {cut:?} {seen:?}");
        assert_eq!(cut, Some((0, 0, 380, 400)));
        assert!(seen.iter().all(|one| *one == (true, 0)), "{kind}");
        assert_eq!(left, 0);
    }
}

/// A plain sheet over the desktop, where the tests look at the display: what
/// is there otherwise is whoever runs them's, and has colours of its own.
struct Sheet(HWND);

impl Sheet {
    fn laid() -> Self {
        use windows::Win32::UI::WindowsAndMessaging::{
            WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
        };
        // SAFETY: a plain window of the test's own, destroyed with this.
        let sheet = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
                windows::core::w!("STATIC"),
                windows::core::w!(""),
                WS_POPUP | WS_VISIBLE,
                40,
                40,
                1200,
                560,
                None,
                None,
                None,
                None,
            )
        };
        messages_are_heard();
        Self(sheet.unwrap())
    }
}

impl Drop for Sheet {
    fn drop(&mut self) {
        // SAFETY: the window this made, destroyed once.
        let _ = unsafe { windows::Win32::UI::WindowsAndMessaging::DestroyWindow(self.0) };
    }
}

/// The window of `a_window_of_another_program`, in a process of its own.
fn another_program(kind: &str) -> (std::process::Child, WindowHandle) {
    use std::io::BufRead;
    let mut program = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["a_window_of_another_program", "--ignored", "--nocapture"])
        .env("GEVREK_TEST_WINDOW", kind)
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let said = std::io::BufReader::new(program.stdout.take().unwrap());
    let window = said
        .lines()
        .map_while(Result::ok)
        .find_map(|line| line.strip_prefix("window ")?.parse().ok())
        .map(WindowHandle)
        .expect("the other program's window");
    (program, window)
}

/// A cut window has the corners it has when it is whole, and what it asked
/// for is not forgotten.
#[test]
fn a_cut_window_keeps_its_corners() {
    use super::out_of_sight::{corners_asked, give_corners};
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::DestroyWindow;
    let mut window_manager = WindowManager::new();
    let window = titled_window_not_seen(Rect::new(120, 90, 600, 400));
    let hwnd = window.to_hwnd();
    let (none, square, round, small) = (
        WindowCorner::Default as i32,
        WindowCorner::DoNotRound as i32,
        WindowCorner::Round as i32,
        WindowCorner::RoundSmall as i32,
    );
    give_corners(hwnd, round);
    // (Before Windows 11 there are no corners to ask for.)
    if corners_asked(hwnd) == round {
        let half = [(window, (0, 0, 400, 2000))];
        // (Without the system's frame, one that asked for none in
        // particular is square unless it is told.)
        for (asked, cut) in [
            (round, round),
            (small, small),
            (square, square),
            (none, round),
        ] {
            give_corners(hwnd, asked);
            window_manager.cut_at_displays(&half);
            assert_eq!(corners_asked(hwnd), cut);
            window_manager.cut_at_displays(&[]);
            assert_eq!(corners_asked(hwnd), asked);
        }
        // Asked for by a rule while it is cut.
        window_manager.cut_at_displays(&half);
        window_manager
            .set_window_corner_preference(window, WindowCorner::DoNotRound)
            .unwrap();
        window_manager.cut_at_displays(&half);
        assert_eq!(corners_asked(hwnd), square);
        window_manager.cut_at_displays(&[]);
        assert_eq!(corners_asked(hwnd), square);
    }
    // SAFETY: the window this test made, destroyed once.
    unsafe {
        let _ = DestroyWindow(hwnd);
    }
}

/// How much of the display between these columns, near its top, has the
/// colour the tests give a border, which nothing else there has.
fn magenta_seen(from: i32, to: i32) -> usize {
    use windows::Win32::Graphics::Dwm::DwmFlush;
    use windows::Win32::Graphics::Gdi::*;
    messages_are_heard();
    // SAFETY: the display is only read, into a bitmap that is let go of.
    let pixels = unsafe {
        for _ in 0..4 {
            let _ = DwmFlush();
        }
        let (wide, high) = (to - from, 480);
        let screen = GetDC(None);
        let memory = CreateCompatibleDC(Some(screen));
        let bitmap = CreateCompatibleBitmap(screen, wide, high);
        let before = SelectObject(memory, bitmap.into());
        BitBlt(memory, 0, 0, wide, high, Some(screen), from, 60, SRCCOPY).unwrap();
        SelectObject(memory, before);
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: wide,
                biHeight: -high,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = vec![0u32; (wide * high) as usize];
        let lines = GetDIBits(
            memory,
            bitmap,
            0,
            high as u32,
            Some(pixels.as_mut_ptr() as *mut _),
            &mut info,
            DIB_RGB_COLORS,
        );
        assert_eq!(lines, high);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(memory);
        ReleaseDC(None, screen);
        pixels
    };
    let count = pixels
        .iter()
        .filter(|pixel| {
            let (r, g, b) = (*pixel >> 16 & 255, *pixel >> 8 & 255, *pixel & 255);
            r > 90 && b > 90 && g < 60
        })
        .count();
    count
}

/// A window that is asked to hide again while it is on its way out
/// with its workspace belongs where it did before it set out, not
/// where its way out ends.
#[test]
fn a_window_hidden_again_on_its_way_out_keeps_its_place() {
    let _alone = crate::runtime::test_support::alone_with_the_journal();
    use windows::Win32::UI::WindowsAndMessaging::DestroyWindow;
    let mut window_manager = WindowManager::new();
    window_manager.set_animation_profile(workspace_slide_profile(false, false));
    let window = shown_window_out_of_sight();
    let home = Rect::new(-30000, -30000, 600, 400);
    window_manager.batch_move_resize(&[(window, home)]).unwrap();

    window_manager.workspace_gives_way();
    window_manager.hide_window(window).unwrap();
    let _ = window_manager.begin_workspace_transition(&[], 800, 0);
    assert!(window_manager.going_out.leaving.contains_key(&window));
    std::thread::sleep(Duration::from_millis(30));
    window_manager.tick_runtime_animations().unwrap();
    assert_ne!(window_manager.get_window_rect(window).unwrap(), home);

    window_manager.workspace_gives_way();
    window_manager.hide_window(window).unwrap();
    assert_eq!(window_manager.going_out.waiting, vec![(window, home)]);
    assert_eq!(window_manager.hidden_place(window), Some(home));

    window_manager.show_window(window).unwrap();
    messages_are_heard();
    assert_eq!(window_manager.get_window_rect(window).unwrap(), home);
    // SAFETY: the window this test made, destroyed once.
    unsafe {
        let _ = DestroyWindow(HWND(window.0 as _));
    }
}

/// Where nothing moves, the windows of a workspace that gives way
/// stay shown until those of the one that comes are there: hidden at
/// once, the bare desktop was seen between the two.
#[test]
fn where_nothing_moves_a_workspace_stays_until_the_next_is_there() {
    let _alone = crate::runtime::test_support::alone_with_the_journal();
    use windows::Win32::UI::WindowsAndMessaging::DestroyWindow;
    let mut window_manager = WindowManager::new();
    use super::HELD_FOR_THE_NEXT;
    // (As with the workspace's animation switched off.)
    window_manager.set_animation_profile(crate::settings::AnimationProfile {
        workspace: crate::settings::AnimationChannelProfile::new(
            false,
            400,
            crate::settings::AnimationCurve::Linear,
        ),
        ..workspace_slide_profile(false, false)
    });
    assert!(!window_manager
        .animation_scheduler
        .moves(super::TransitionScope::Workspace));
    let window = shown_window_out_of_sight();
    let home = Rect::new(-30000, -30000, 600, 400);
    window_manager.batch_move_resize(&[(window, home)]).unwrap();

    window_manager.workspace_gives_way();
    window_manager.hide_window(window).unwrap();
    let _ = window_manager.begin_workspace_transition(&[], 800, 0);
    window_manager.tick_runtime_animations().unwrap();
    messages_are_heard();
    assert!(is_shown(window), "still there while the next one comes");

    std::thread::sleep(HELD_FOR_THE_NEXT + Duration::from_millis(20));
    window_manager.tick_runtime_animations().unwrap();
    messages_are_heard();
    assert!(!is_shown(window), "and hidden when it is");
    assert!(window_manager.going_out.leaving.is_empty());
    assert_eq!(window_manager.hidden_place(window), Some(home));

    // Shown again before its time was over, it stays.
    window_manager.show_window(window).unwrap();
    window_manager.workspace_gives_way();
    window_manager.hide_window(window).unwrap();
    let _ = window_manager.begin_workspace_transition(&[], 800, 0);
    window_manager.show_window(window).unwrap();
    std::thread::sleep(HELD_FOR_THE_NEXT + Duration::from_millis(20));
    window_manager.tick_runtime_animations().unwrap();
    messages_are_heard();
    assert!(is_shown(window));
    // SAFETY: the window this test made, destroyed once.
    unsafe {
        let _ = DestroyWindow(HWND(window.0 as _));
    }
}

/// What a program shows beside its windows that belongs to none of
/// them (a notification it draws itself) goes with the last of its
/// windows that is in sight, and stays while another one is.
#[test]
fn what_a_program_shows_beside_its_windows_goes_with_the_last_of_them() {
    let (own, beside) = (hidden_window(), shown_window_out_of_sight());
    let (own, beside) = (HWND(own.0 as _), HWND(beside.0 as _));
    assert_eq!(super::companions_on_screen(own, |_| false), vec![beside]);
    // Another window of the program is still to be seen.
    assert!(super::companions_on_screen(own, |other| other == beside).is_empty());
    // Nothing goes with itself, and nothing that is not shown.
    assert!(super::companions_on_screen(beside, |_| false).is_empty());
    // SAFETY: the window this test made, destroyed once.
    unsafe {
        let _ = DestroyWindow(own);
        let _ = DestroyWindow(beside);
    }
}

/// The moves of one window are sent the same way until one sent by
/// post has been carried out.
#[test]
fn a_posted_move_stands_until_it_is_carried_out() {
    let asked = (10, 20, 300, 200);
    let short = Duration::from_millis(50);
    // Not there yet: the next one is posted as well.
    assert!(posted_move_stands(asked, Some((0, 0, 300, 200)), short));
    // Carried out, or the window is gone: no longer.
    assert!(!posted_move_stands(asked, Some(asked), short));
    assert!(!posted_move_stands(asked, None, short));
    // A program that put its window elsewhere than asked is not
    // waited for without end.
    assert!(!posted_move_stands(
        asked,
        Some((0, 0, 300, 200)),
        POSTED_MOVE_LIMIT
    ));
}

/// A window that was sent a move by post gets its next move by post
/// too, while the first has not been carried out.
#[test]
fn a_window_with_a_posted_move_under_way_is_moved_by_post() {
    use windows::Win32::UI::WindowsAndMessaging::DestroyWindow;
    let window = shown_window_out_of_sight();
    let hwnd = HWND(window.0 as _);
    assert!(!move_must_be_posted(hwnd));
    // (Asked for a place it is not at.)
    note_posted_move(hwnd, (-29000, -29000, 200, 150));
    assert!(move_must_be_posted(hwnd));
    // (It is where it was asked to be: carried out.)
    note_posted_move(hwnd, (-30000, -30000, 200, 150));
    assert!(!move_must_be_posted(hwnd));
    assert!(!move_must_be_posted(hwnd));
    // SAFETY: the window this test made, destroyed once.
    unsafe {
        let _ = DestroyWindow(hwnd);
    }
}

/// A window that is minimized "is" where the system keeps its mark:
/// far off every display, as small as a title. Going out with its
/// workspace and coming with it, it is moved by nothing. (Taken as
/// the place it has, that was where it was put: brought back while
/// its workspace came, or after it had gone, it was very small and
/// out of sight, whatever had been put right before.)
#[test]
fn a_minimized_window_is_not_moved_when_its_workspace_goes_and_comes() {
    // (It hides a window, which the process's journal of hidden
    // windows then names: no test that shows what the journal names
    // may run meanwhile.)
    let _alone = crate::runtime::test_support::alone_with_the_journal();
    use windows::Win32::UI::WindowsAndMessaging::{
        DestroyWindow, IsIconic, ShowWindow, SW_MINIMIZE, SW_RESTORE, SW_SHOWNA,
    };
    let home = Rect::new(-30000, -30000, 600, 400);
    let settle = |window_manager: &mut WindowManager| {
        let deadline = Instant::now() + Duration::from_millis(1200);
        while Instant::now() < deadline {
            window_manager.tick_runtime_animations().unwrap();
            messages_are_heard();
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    for (pictures, comes) in [(false, false), (false, true), (true, false), (true, true)] {
        let mut window_manager = WindowManager::new();
        window_manager.set_animation_profile(workspace_slide_profile(pictures, false));
        let window = shown_window_out_of_sight();
        let hwnd = HWND(window.0 as _);
        window_manager.batch_move_resize(&[(window, home)]).unwrap();
        // SAFETY: plain calls on a window this test made.
        unsafe {
            let _ = ShowWindow(hwnd, SW_MINIMIZE);
        }
        messages_are_heard();
        // SAFETY: plain calls on a window this test made.
        assert!(unsafe { IsIconic(hwnd) }.as_bool());
        if comes {
            // Its workspace comes, with the place the system says
            // the window is at; and the window is brought back (as
            // one that is given the keyboard is).
            let said = window_manager.get_window_rect(window).unwrap();
            assert_ne!(said, home);
            let _ = window_manager.begin_workspace_transition(&[(window, said)], 800, 0);
            // SAFETY: plain calls on a window this test made.
            unsafe {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            settle(&mut window_manager);
        } else {
            // Its workspace goes; later the window is brought back.
            window_manager.workspace_gives_way();
            window_manager.hide_window(window).unwrap();
            let _ = window_manager.begin_workspace_transition(&[], 800, 0);
            settle(&mut window_manager);
            // SAFETY: plain calls on a window this test made.
            unsafe {
                let _ = ShowWindow(hwnd, SW_SHOWNA);
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            settle(&mut window_manager);
        }
        assert_eq!(
            window_manager.get_window_rect(window).unwrap(),
            home,
            "pictures: {pictures}, comes: {comes}"
        );
        // SAFETY: the window this test made, destroyed once.
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }
}

#[test]
fn a_workspace_gives_way_as_pictures_and_its_windows_stay_where_they_are() {
    use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE, SW_SHOWNA};
    let mut window_manager = WindowManager::new();
    window_manager.set_animation_profile(workspace_slide_profile(true, true));
    let (going, coming) = (shown_window_out_of_sight(), shown_window_out_of_sight());
    let home = Rect::new(-30000, -30000, 600, 400);
    let tile = Rect::new(-30000, -29000, 500, 300);
    window_manager
        .batch_move_resize(&[(going, home), (coming, tile)])
        .unwrap();
    // SAFETY: plain calls on a window this test made.
    unsafe {
        let _ = ShowWindow(HWND(coming.0 as _), SW_HIDE);
    }

    // As a change of workspace goes: the old one's window is asked to
    // hide and stays shown, the new one's is laid out while hidden,
    // the change begins, the new one's window is shown.
    window_manager.workspace_gives_way();
    window_manager.hide_window(going).unwrap();
    assert!(is_shown(going));
    assert!(window_manager
        .begin_workspace_transition(&[(coming, tile)], 800, 0)
        .unwrap());
    // SAFETY: plain calls on a window this test made.
    unsafe {
        let _ = ShowWindow(HWND(coming.0 as _), SW_SHOWNA);
    }
    // Both are pictures of themselves; neither window has moved, and
    // neither is seen itself. Their shadow and glow rest.
    for (window, place) in [(going, home), (coming, tile)] {
        assert!(window_manager.stand_ins.has(window));
        assert_eq!(window_manager.get_window_rect(window).unwrap(), place);
        assert_eq!(layered_alpha(window), Some(0));
        assert!(window_manager.effects_resting.contains(&window));
    }
    let (went_from, came_from) = (
        window_manager.stand_ins.rect(going).unwrap(),
        window_manager.stand_ins.rect(coming).unwrap(),
    );
    assert_eq!(went_from, home);
    assert_ne!(came_from, tile);

    std::thread::sleep(Duration::from_millis(30));
    window_manager.tick_runtime_animations().unwrap();
    // Under way: the pictures have moved, the windows have not.
    assert_ne!(window_manager.stand_ins.rect(going).unwrap(), went_from);
    assert_ne!(window_manager.stand_ins.rect(coming).unwrap(), came_from);
    assert_eq!(window_manager.get_window_rect(going).unwrap(), home);
    assert_eq!(window_manager.get_window_rect(coming).unwrap(), tile);

    let deadline = Instant::now() + Duration::from_secs(4);
    while window_manager.active_animation_count() > 0 && Instant::now() < deadline {
        window_manager.tick_runtime_animations().unwrap();
        messages_are_heard();
        std::thread::sleep(Duration::from_millis(5));
    }
    // Over: the new one's window is seen itself, in its place; the old
    // one's is hidden where it was, as solid as it was for the next
    // time; no picture is left, and the effects are back.
    assert_eq!(window_manager.stand_ins.count(), 0);
    assert!(window_manager.pictures_going.is_empty());
    assert!(window_manager.effects_resting.is_empty());
    assert!(is_shown(coming));
    assert_eq!(layered_alpha(coming), None);
    assert_eq!(window_manager.get_window_rect(coming).unwrap(), tile);
    assert!(!is_shown(going));
    assert_eq!(layered_alpha(going), None);
    assert_eq!(window_manager.get_window_rect(going).unwrap(), home);
    // SAFETY: the window this test made, destroyed once.
    unsafe {
        let _ = DestroyWindow(HWND(going.0 as _));
        let _ = DestroyWindow(HWND(coming.0 as _));
    }
}

#[test]
fn an_overview_shows_pictures_of_the_windows_and_leaves_them_as_they_are() {
    let _alone = super::super::overview::alone();
    let mut window_manager = WindowManager::new();
    window_manager.set_animation_profile(workspace_slide_profile(false, false));
    let (one, two) = (shown_window_out_of_sight(), shown_window_out_of_sight());
    let (home_one, home_two) = (
        Rect::new(-30000, -30000, 900, 700),
        Rect::new(-29000, -30000, 600, 400),
    );
    window_manager
        .batch_move_resize(&[(one, home_one), (two, home_two)])
        .unwrap();
    let area = Rect::new(-30000, -30000, 1600, 900);

    assert!(window_manager.toggle_window_overview(&[one, two], area));
    assert!(window_manager.window_overview_is_shown());
    // Each is a picture of itself, which starts where the window is;
    // the windows are unseen, where they were and as large.
    for (window, home) in [(one, home_one), (two, home_two)] {
        assert_eq!(window_manager.stand_ins.rect(window), Some(home));
        assert_eq!(window_manager.get_window_rect(window).unwrap(), home);
        assert_eq!(layered_alpha(window), Some(0));
    }
    let deadline = Instant::now() + Duration::from_secs(4);
    while (window_manager
        .animation_scheduler
        .rect_target(one)
        .is_some()
        || window_manager
            .animation_scheduler
            .rect_target(two)
            .is_some())
        && Instant::now() < deadline
    {
        window_manager.tick_runtime_animations().unwrap();
        messages_are_heard();
        std::thread::sleep(Duration::from_millis(5));
    }
    // The pictures have arrived: small, in the area, and they stay
    // for as long as the overview does.
    for _ in 0..5 {
        window_manager.tick_runtime_animations().unwrap();
        messages_are_heard();
    }
    for (window, home) in [(one, home_one), (two, home_two)] {
        let picture = window_manager.stand_ins.rect(window).unwrap();
        assert!(picture.width < home.width && picture.height < home.height);
        assert!(picture.x >= area.x && picture.x + picture.width <= area.x + area.width);
        assert!(picture.y >= area.y && picture.y + picture.height <= area.y + area.height);
        assert_eq!(window_manager.get_window_rect(window).unwrap(), home);
        assert_eq!(layered_alpha(window), Some(0));
    }
    assert!(window_manager.window_overview_is_shown());

    // Put away: the pictures go back, and the windows are seen
    // themselves again, where they always were.
    assert!(!window_manager.toggle_window_overview(&[one, two], area));
    assert!(!window_manager.window_overview_is_shown());
    let deadline = Instant::now() + Duration::from_secs(4);
    while window_manager.active_animation_count() > 0 && Instant::now() < deadline {
        window_manager.tick_runtime_animations().unwrap();
        messages_are_heard();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(window_manager.stand_ins.count(), 0);
    assert!(window_manager.overview_leaving.is_empty());
    assert!(window_manager.effects_resting.is_empty());
    for (window, home) in [(one, home_one), (two, home_two)] {
        assert!(is_shown(window));
        assert_eq!(layered_alpha(window), None);
        assert_eq!(window_manager.get_window_rect(window).unwrap(), home);
    }
    // SAFETY: the window this test made, destroyed once.
    unsafe {
        let _ = DestroyWindow(HWND(one.0 as _));
        let _ = DestroyWindow(HWND(two.0 as _));
    }
}

#[test]
fn a_window_that_is_being_hidden_is_out_of_sight_for_its_border() {
    let mut window_manager = WindowManager::new();
    window_manager.set_animation_profile(workspace_slide_profile(false, false));
    let window = shown_window_out_of_sight();
    let home = Rect::new(-30000, -30000, 600, 400);
    window_manager.batch_move_resize(&[(window, home)]).unwrap();
    assert!(!window_manager.kept_out_of_sight(window));

    // Hidden, as a window that leaves a workspace is: asked for, and
    // not done yet (the message is not heard here). Windows still
    // calls it visible; for its border it is out of sight already.
    window_manager.hide_window(window).unwrap();
    assert!(is_shown(window));
    assert!(window_manager.kept_out_of_sight(window));
    messages_are_heard();
    assert!(!is_shown(window));
    assert!(window_manager.kept_out_of_sight(window));

    // Shown again, it is to be seen, and its border with it.
    window_manager.show_window(window).unwrap();
    messages_are_heard();
    assert!(!window_manager.kept_out_of_sight(window));

    // One that goes out with its workspace keeps its border on the
    // way, and loses it when it is hidden at the end of it.
    window_manager.workspace_gives_way();
    window_manager.hide_window(window).unwrap();
    assert!(is_shown(window));
    assert!(!window_manager.kept_out_of_sight(window));
    window_manager.stop_going_out(window, true);
    assert!(window_manager.kept_out_of_sight(window));
    messages_are_heard();
    assert!(!is_shown(window));

    window_manager.show_window(window).unwrap();
    messages_are_heard();
    // SAFETY: the window this test made, destroyed once.
    unsafe {
        let _ = DestroyWindow(HWND(window.0 as _));
    }
}

/// A window that comes in with its workspace as a picture is shown by
/// a message it answers when it gets to it: its picture stays until
/// then, and comes in. (It was put away at the first step, the window
/// being "hidden", and the window was there all at once.)
#[test]
fn a_picture_comes_in_though_its_window_is_not_there_yet() {
    let _alone = crate::runtime::test_support::alone_with_the_journal();
    let mut window_manager = WindowManager::new();
    window_manager.set_animation_profile(workspace_slide_profile(true, false));
    let coming = shown_window_out_of_sight();
    let tile = Rect::new(-30000, -29000, 500, 300);
    window_manager.batch_move_resize(&[(coming, tile)]).unwrap();
    window_manager.hide_window(coming).unwrap();
    messages_are_heard();
    assert!(!is_shown(coming));

    assert!(window_manager
        .begin_workspace_transition(&[(coming, tile)], 800, 0)
        .unwrap());
    window_manager.show_window(coming).unwrap();
    assert!(!is_shown(coming));
    let came_from = window_manager.stand_ins.rect(coming).unwrap();

    std::thread::sleep(Duration::from_millis(30));
    window_manager.tick_runtime_animations().unwrap();
    // Not there yet, and its picture is on its way all the same.
    assert!(!is_shown(coming));
    assert!(window_manager.stand_ins.has(coming));
    assert_ne!(window_manager.stand_ins.rect(coming).unwrap(), came_from);

    let deadline = Instant::now() + Duration::from_secs(4);
    while window_manager.active_animation_count() > 0 && Instant::now() < deadline {
        window_manager.tick_runtime_animations().unwrap();
        messages_are_heard();
        std::thread::sleep(Duration::from_millis(5));
    }
    window_manager.tick_runtime_animations().unwrap();
    // Over: the window is seen itself, in its place.
    assert!(is_shown(coming));
    assert!(!window_manager.stand_ins.has(coming));
    assert_eq!(layered_alpha(coming), None);
    assert_eq!(window_manager.get_window_rect(coming).unwrap(), tile);
    assert!(window_manager.coming_into_sight.is_empty());
    // SAFETY: the window this test made, destroyed once.
    unsafe {
        let _ = DestroyWindow(HWND(coming.0 as _));
    }
}

/// A window shown again is there when it gets to the message, not
/// when it is asked for: its border, left hidden meanwhile, is shown
/// when the window is there. (It stayed hidden until the window had
/// had the keyboard once.)
#[test]
fn a_border_comes_back_when_its_window_is_there_again() {
    let _alone = crate::runtime::test_support::alone_with_the_journal();
    let mut window_manager = WindowManager::new();
    window_manager.set_animation_profile(workspace_slide_profile(false, false));
    let (window, home) = bordered_test_window(&mut window_manager);
    let border = window_manager.border_windows[&window].border_hwnd;
    border_is_seen_once_drawn(&mut window_manager, border);

    window_manager.hide_window(window).unwrap();
    messages_are_heard();
    assert!(!is_shown(window) && !is_shown(border));

    // Asked for, and not there yet: so its border is not either,
    // whoever places it meanwhile.
    window_manager.show_window(window).unwrap();
    let _ = window_manager.update_border_position_explicit(
        window,
        home.x,
        home.y,
        home.width,
        home.height,
    );
    window_manager.tick_runtime_animations().unwrap();
    assert!(!is_shown(window) && !is_shown(border));

    messages_are_heard();
    assert!(is_shown(window));
    window_manager.tick_runtime_animations().unwrap();
    assert!(is_shown(border), "the border is back with its window");
    assert!(window_manager.coming_into_sight.is_empty());

    // One hidden again before it was there has none to come.
    window_manager.hide_window(window).unwrap();
    messages_are_heard();
    window_manager.show_window(window).unwrap();
    window_manager.hide_window(window).unwrap();
    messages_are_heard();
    window_manager.tick_runtime_animations().unwrap();
    assert!(!is_shown(border));
    assert!(window_manager.coming_into_sight.is_empty());

    let _ = window_manager.remove_border(window);
    // SAFETY: the window this test made, destroyed once.
    unsafe {
        let _ = DestroyWindow(HWND(window.0 as _));
    }
}

/// A window its program hides (one that closes, or goes to the tray)
/// takes its border along, whatever is still under way for the border:
/// the keyboard goes to another window at that moment, and the change
/// of colour that follows showed the border again, around nothing.
#[test]
fn a_border_is_not_shown_again_around_a_window_its_program_hid() {
    use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};
    let _alone = crate::runtime::test_support::alone_with_the_journal();
    let mut window_manager = WindowManager::new();
    window_manager.set_animation_profile(workspace_slide_profile(false, false));
    let (window, _) = bordered_test_window(&mut window_manager);
    let border = window_manager.border_windows[&window].border_hwnd;
    border_is_seen_once_drawn(&mut window_manager, border);

    // SAFETY: a window this test made.
    unsafe {
        let _ = ShowWindow(HWND(window.0 as _), SW_HIDE);
    }
    window_manager.hide_border(window).unwrap();
    assert!(!is_shown(window) && !is_shown(border));

    window_manager
        .apply_border_visual(window, (1, 2, 3), 200)
        .unwrap();
    assert!(!is_shown(border), "a new colour does not show it");

    let _ = window_manager.remove_border(window);
    // SAFETY: the window this test made, destroyed once.
    unsafe {
        let _ = DestroyWindow(HWND(window.0 as _));
    }
}

/// A border whose window went out of sight without anybody saying so
/// goes at the next pass, and is back when the window is.
#[test]
fn a_border_left_around_nothing_goes_with_the_next_pass() {
    use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};
    let _alone = crate::runtime::test_support::alone_with_the_journal();
    let mut window_manager = WindowManager::new();
    window_manager.set_animation_profile(workspace_slide_profile(false, false));
    let (window, _) = bordered_test_window(&mut window_manager);
    let border = window_manager.border_windows[&window].border_hwnd;
    border_is_seen_once_drawn(&mut window_manager, border);

    // SAFETY: a window this test made.
    unsafe {
        let _ = ShowWindow(HWND(window.0 as _), SW_HIDE);
    }
    assert!(is_shown(border), "nobody was told");
    window_manager.tick_runtime_animations().unwrap();
    assert!(!is_shown(border));

    // SAFETY: a window this test made.
    unsafe {
        let _ = ShowWindow(
            HWND(window.0 as _),
            windows::Win32::UI::WindowsAndMessaging::SW_SHOWNOACTIVATE,
        );
    }
    window_manager.tick_runtime_animations().unwrap();
    assert!(is_shown(border), "the border is back with its window");

    // Gone altogether.
    // SAFETY: the window this test made, destroyed once.
    unsafe {
        let _ = DestroyWindow(HWND(window.0 as _));
    }
    window_manager.tick_runtime_animations().unwrap();
    assert!(!is_shown(border));
    let _ = window_manager.remove_border(window);
}

/// A window that is closed by gevrek fades away without its border
/// standing around it, for as long as its program takes to close it;
/// one that stays open after all has its border again.
#[test]
fn a_window_that_fades_out_to_close_has_no_border() {
    let _alone = crate::runtime::test_support::alone_with_the_journal();
    let mut window_manager = WindowManager::new();
    let (window, _) = bordered_test_window(&mut window_manager);
    let border = window_manager.border_windows[&window].border_hwnd;
    border_is_seen_once_drawn(&mut window_manager, border);
    let mut profile = workspace_slide_profile(false, false);
    profile.window_exit_style = crate::settings::WindowTransitionStyle::Fade;
    profile.window.enabled = true;
    profile.window.duration_ms = 40;
    window_manager.set_animation_profile(profile);

    window_manager.close_window(window).unwrap();
    assert!(window_manager.animation_scheduler.is_close_pending(window));
    assert!(!is_shown(border), "gone as the window begins to go");
    // (The window does not hear that it is to close: its messages are
    // not looked at here.)
    let end = Instant::now() + Duration::from_secs(4);
    while !window_manager.close_checks.contains_key(&window) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(10));
        window_manager.tick_runtime_animations().unwrap();
        assert!(!is_shown(border));
    }
    assert!(window_manager.close_checks.contains_key(&window));
    window_manager
        .apply_border_visual(window, (1, 2, 3), 200)
        .unwrap();
    assert!(!is_shown(border), "asked to close, and not closed yet");

    std::thread::sleep(super::CLOSE_CHECK_DELAY);
    window_manager.tick_runtime_animations().unwrap();
    assert!(is_shown(border), "it stayed open: its border is back");

    let _ = window_manager.remove_border(window);
    // SAFETY: the window this test made, destroyed once.
    unsafe {
        let _ = DestroyWindow(HWND(window.0 as _));
    }
}

/// What gevrek holds of its own windows stays so (the reading of the
/// backend's `unsafe`, 2026-12-01): a border is not closed by
/// whoever asks it to, so its handle names it as long as gevrek
/// holds it; what a window keeps is taken for a strip's data only of
/// a strip; and a region made for a window that is gone is let go of.
#[test]
fn what_gevrek_made_is_its_own_to_take_away() {
    use super::{give_region, stackbar_data_of};
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::Graphics::Gdi::{CreateRectRgn, DeleteObject, GetWindowRgn, RGN_ERROR};
    use windows::Win32::UI::WindowsAndMessaging::{
        IsWindow, SendMessageW, SetWindowLongPtrW, GWLP_USERDATA, WM_CLOSE,
    };
    let _alone = crate::runtime::test_support::alone_with_the_journal();
    let mut window_manager = WindowManager::new();
    // (A program's own window, as only such a one has a border.)
    let window = {
        use windows::Win32::UI::WindowsAndMessaging::{
            WS_EX_APPWINDOW, WS_EX_TOOLWINDOW, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
        };
        // SAFETY: a plain window of the test's own, made on this thread
        // and destroyed by the test.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_APPWINDOW,
                windows::core::w!("STATIC"),
                windows::core::w!("gevrek border test window"),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                -30000,
                -30000,
                600,
                400,
                None,
                None,
                None,
                None,
            )
        }
        .expect("create shown test window");
        WindowHandle(hwnd.0 as isize)
    };
    let home = Rect::new(-30000, -30000, 600, 400);
    let look = gevrek_engine::workspace::BorderLook {
        enabled: true,
        width: 4,
        offset: 0,
        style: gevrek_model::graph::BorderStyle::Square,
        active_color: (64, 224, 208),
        inactive_color: (128, 128, 128),
        active_alpha: 255,
        inactive_alpha: 255,
        floating: false,
    };
    window_manager
        .decorate_window_at(window, home, &look, false)
        .unwrap();
    let border = window_manager.border_windows[&window].border_hwnd;
    let border_hwnd = HWND(border.0 as _);
    // SAFETY: plain calls on windows this test and its window manager
    // made on this thread; the regions are made here and given away
    // or let go of here.
    unsafe {
        // Asked to close, as any program may ask: still there.
        SendMessageW(border_hwnd, WM_CLOSE, Some(WPARAM(0)), Some(LPARAM(0)));
        assert!(IsWindow(Some(border_hwnd)).as_bool(), "a border was closed");

        // The border keeps a number that is no address: nothing takes
        // it for a strip's data, though it is this thread's window.
        assert!(stackbar_data_of(border_hwnd).is_none());
        let plain = HWND(window.0 as _);
        SetWindowLongPtrW(plain, GWLP_USERDATA, 0x1234);
        assert!(stackbar_data_of(plain).is_none());
        SetWindowLongPtrW(plain, GWLP_USERDATA, 0);

        // A region a window takes is the window's.
        assert!(give_region(plain, CreateRectRgn(0, 0, 10, 10)));
        let probe = CreateRectRgn(0, 0, 0, 0);
        assert!(GetWindowRgn(plain, probe) != RGN_ERROR);
        let _ = DeleteObject(probe.into());

        // Gevrek's own way takes the border away, once.
        window_manager.remove_border(window).unwrap();
        assert!(!IsWindow(Some(border_hwnd)).as_bool());
        assert!(!window_manager.border_windows.contains_key(&window));

        // One made for a window that is gone is not taken, and so
        // let go of there. (That it is gone cannot be asked: Windows
        // keeps the handle of a region that was let go of for the
        // next one, and answers for it as before.)
        let _ = DestroyWindow(plain);
        assert!(!give_region(plain, CreateRectRgn(0, 0, 10, 10)));
    }
}

#[test]
fn an_overview_ends_when_a_window_of_it_goes() {
    let _alone = super::super::overview::alone();
    let mut window_manager = WindowManager::new();
    window_manager.set_animation_profile(workspace_slide_profile(false, false));
    let (one, two) = (shown_window_out_of_sight(), shown_window_out_of_sight());
    let area = Rect::new(-30000, -30000, 1600, 900);
    assert!(window_manager.toggle_window_overview(&[one, two], area));
    // Nothing to show: no overview.
    let mut other = WindowManager::new();
    assert!(!other.toggle_window_overview(&[], area));
    // SAFETY: the window this test made, destroyed once.
    unsafe {
        let _ = DestroyWindow(HWND(two.0 as _));
    }
    let deadline = Instant::now() + Duration::from_secs(4);
    while (window_manager.window_overview_is_shown() || window_manager.active_animation_count() > 0)
        && Instant::now() < deadline
    {
        window_manager.tick_runtime_animations().unwrap();
        messages_are_heard();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!window_manager.window_overview_is_shown());
    assert_eq!(window_manager.stand_ins.count(), 0);
    assert_eq!(layered_alpha(one), None);
    // SAFETY: the window this test made, destroyed once.
    unsafe {
        let _ = DestroyWindow(HWND(one.0 as _));
    }
}

/// Two windows of a space: one in view with the keyboard, one out of
/// view and hidden, and how they are seen from far away.
fn a_space_from_far_away(
    window_manager: &mut WindowManager,
) -> (WindowHandle, WindowHandle, gevrek_engine::far_view::FarView) {
    use gevrek_engine::far_view::{FarView, Standing};
    window_manager.set_animation_profile(workspace_slide_profile(false, false));
    let (seen, away) = (shown_window_out_of_sight(), shown_window_out_of_sight());
    // (Known to gevrek: else the one is taken for what the program
    // shows beside the other, and is hidden with it.)
    window_manager.register_for_tests(seen, "seen");
    window_manager.register_for_tests(away, "away");
    let area = Rect::new(-30000, -30000, 1600, 900);
    let home = Rect::new(-30000, -30000, 800, 900);
    window_manager
        .batch_move_resize(&[(seen, home), (away, home)])
        .unwrap();
    window_manager.hide_window(away).unwrap();
    runs_until(window_manager, |_| !is_shown(away));
    assert!(!is_shown(away));
    let of = |window, x| Standing {
        window,
        home: Rect::new(area.x + x, area.y, 800, 900),
        place: Rect::new(x, 0, 800, 900),
        on_canvas: true,
        focused: window == seen,
    };
    let windows = vec![of(seen, 0), of(away, 1600)];
    let far = FarView::new(area, area, (0, 0), false, true, windows).unwrap();
    (seen, away, far)
}

fn picture_of(far: &gevrek_engine::far_view::FarView, window: WindowHandle) -> Rect {
    let pictures = far.pictures();
    let found = pictures.iter().find(|picture| picture.window == window);
    found.unwrap().rect
}

fn runs_until(window_manager: &mut WindowManager, done: impl Fn(&WindowManager) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(4);
    while !done(window_manager) && Instant::now() < deadline {
        window_manager.tick_runtime_animations().unwrap();
        messages_are_heard();
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn destroyed(windows: &[WindowHandle]) {
    for window in windows {
        super::super::hidden_journal::record_shown(*window);
        // SAFETY: a window this test made, destroyed once.
        unsafe {
            let _ = DestroyWindow(HWND(window.0 as _));
        }
    }
}

#[test]
fn a_hidden_window_of_a_space_is_shown_unseen_for_its_picture_alone() {
    let _alone = super::super::overview::alone();
    let mut window_manager = WindowManager::new();
    let (seen, away, far) = a_space_from_far_away(&mut window_manager);
    assert!(window_manager.toggle_space_overview(far.clone()));
    runs_until(&mut window_manager, |manager| {
        is_shown(away)
            && [seen, away]
                .iter()
                .all(|window| manager.animation_scheduler.rect_target(*window).is_none())
    });
    // Both have a picture; the hidden one is there, see-through, and
    // still counts as hidden, not as shown by its program.
    assert_eq!(window_manager.stand_ins.count(), 2);
    assert!(is_shown(away));
    assert_eq!(layered_alpha(away), Some(0));
    assert!(super::super::hidden_journal::is_hidden(away));
    assert!(!window_manager.shown_while_put_away(away));
    assert_eq!(
        window_manager.stand_ins.rect(away),
        Some(picture_of(&far, away))
    );
    // Put away: hidden again, and as solid as it was.
    assert!(!window_manager.toggle_space_overview(far));
    runs_until(&mut window_manager, |manager| {
        manager.stand_ins.count() == 0 && manager.solid_later.is_empty() && !is_shown(away)
    });
    assert_eq!(window_manager.stand_ins.count(), 0);
    assert!(!is_shown(away));
    assert!(super::super::hidden_journal::is_hidden(away));
    assert_eq!(layered_alpha(away), None);
    assert!(is_shown(seen));
    assert_eq!(layered_alpha(seen), None);
    assert!(window_manager.shown_for_pictures.is_empty());
    assert!(window_manager.space_landing.is_empty());
    destroyed(&[seen, away]);
}

/// A window that is cut at its display's edge is whole in the overview,
/// and cut again before it is seen itself.
#[test]
fn a_cut_window_is_whole_from_far_away() {
    use super::out_of_sight::shape_box;
    use super::HwndExt as _;
    let _alone = super::super::overview::alone();
    let mut window_manager = WindowManager::new();
    let (seen, away, far) = a_space_from_far_away(&mut window_manager);
    let to_cut = [(seen, (-31000, -31000, -29600, -28000))];
    window_manager.cut_at_displays(&to_cut);
    let cut = shape_box(seen.to_hwnd());
    assert!(cut.is_some());

    assert!(window_manager.toggle_space_overview(far.clone()));
    assert_eq!(shape_box(seen.to_hwnd()), None);
    // (Every pass says it again.)
    window_manager.cut_at_displays(&to_cut);
    assert_eq!(shape_box(seen.to_hwnd()), None);

    // Whole on its way back, and cut by the time it is solid.
    assert!(!window_manager.toggle_space_overview(far));
    window_manager.cut_at_displays(&to_cut);
    if window_manager.stand_ins.has(seen) {
        assert_eq!(shape_box(seen.to_hwnd()), None);
    }
    runs_until(&mut window_manager, |manager| !manager.stand_ins.has(seen));
    assert_eq!(layered_alpha(seen), None);
    assert_eq!(shape_box(seen.to_hwnd()), cut);
    runs_until(&mut window_manager, |manager| {
        manager.stand_ins.count() == 0 && !is_shown(away)
    });
    destroyed(&[seen, away]);
}

#[test]
fn a_picture_dragged_from_far_away_takes_its_window_along() {
    use super::super::overview::{tell, Said};
    use gevrek_engine::far_view::CanvasChange;
    // (What is said is said to the one overview there is.)
    let _alone = super::super::overview::alone();
    let mut window_manager = WindowManager::new();
    let (seen, away, far) = a_space_from_far_away(&mut window_manager);
    assert!(window_manager.toggle_space_overview(far.clone()));
    let was = picture_of(&far, away);
    let (x, y) = (was.x + 20, was.y + 20);
    for said in [
        Said::Down(x, y),
        Said::Pointed(x + 30, y + 40),
        Said::Pressed(x + 30, y + 90),
    ] {
        tell(said);
    }
    window_manager.tick_runtime_animations().unwrap();
    // The picture is there at once, though it was on its way, and the
    // overview goes on.
    let now = window_manager.stand_ins.rect(away).unwrap();
    assert!((now.x - was.x - 30).abs() <= 1 && (now.y - was.y - 90).abs() <= 1);
    assert!(window_manager.window_overview_is_shown());
    assert!(window_manager.canvas_changes.is_empty());
    // Put away: the engine is told where the window stands.
    tell(Said::Key(0x1B));
    window_manager.tick_runtime_animations().unwrap();
    assert!(!window_manager.window_overview_is_shown());
    let changes = std::mem::take(&mut window_manager.canvas_changes);
    let [CanvasChange::Placed { window, place }] = changes[..] else {
        panic!("{changes:?}");
    };
    assert_eq!(window, away);
    assert!(place.x > 1600 && place.y > 90);
    runs_until(&mut window_manager, |manager| {
        manager.stand_ins.count() == 0 && !is_shown(away)
    });

    // The wheel, turned until one is there: the view is told.
    assert!(window_manager.toggle_space_overview(far.clone()));
    for _ in 0..40 {
        tell(Said::Wheel(x, y, 1.0));
    }
    window_manager.tick_runtime_animations().unwrap();
    assert!(!window_manager.window_overview_is_shown());
    assert!(matches!(
        window_manager.canvas_changes[..],
        [CanvasChange::Viewed { window, camera: (800, 0) }] if window == away
    ));
    runs_until(&mut window_manager, |manager| {
        manager.stand_ins.count() == 0
    });
    destroyed(&[seen, away]);
}

/// A space that stays far away goes on wherever the keyboard goes, with the
/// windows there are, until a window of it is chosen.
#[test]
fn a_space_that_stays_far_away_goes_on_until_a_window_is_chosen() {
    use super::super::hidden_journal::is_unseen;
    use super::super::overview::{tell, Said};
    use gevrek_engine::far_view::{CanvasChange, FarView};
    let _alone = super::super::overview::alone();
    let mut window_manager = WindowManager::new();
    let (seen, away, far) = a_space_from_far_away(&mut window_manager);
    let all = far.windows().to_vec();
    let of = |windows: Vec<_>| FarView::new(far.area, far.area, (0, 0), false, true, windows);
    let only = of(vec![all[0]]).unwrap();
    assert!(window_manager.rest_space_far(only, false));
    assert!(window_manager.space_rests_far());
    assert!(is_unseen(seen) && !is_unseen(away));
    // The keyboard goes elsewhere, Escape, a press on the ground: it stays.
    let corner = (far.area.x + 2, far.area.y + 2);
    for said in [
        Said::Left,
        Said::Key(0x1B),
        Said::Down(corner.0, corner.1),
        Said::Pressed(corner.0, corner.1),
    ] {
        tell(said);
    }
    window_manager.tick_runtime_animations().unwrap();
    assert!(window_manager.space_rests_far());
    // Windows of another display are laid out: it stays. A window comes: it
    // has its picture as well, and the one there was keeps its own.
    let elsewhere = shown_window_out_of_sight();
    let place = Rect::new(-26000, -30000, 300, 300);
    window_manager
        .apply_animated_rectangles(&[(elsewhere, place)], crate::dwm::TransitionScope::Layout)
        .unwrap();
    assert!(window_manager.space_rests_far());
    assert!(window_manager.rest_space_far(of(all).unwrap(), false));
    assert!(window_manager.stand_ins.has(seen) && window_manager.stand_ins.has(away));
    assert!(is_unseen(seen) && is_unseen(away));

    // Dragged: the engine is told at once, and once.
    let items = window_manager.overview.0.as_ref().unwrap().items.clone();
    let was = items.iter().find(|(one, _)| *one == away).unwrap().1;
    let (x, y) = (was.x + 20, was.y + 20);
    let drag = [
        Said::Down(x, y),
        Said::Pointed(x, y + 40),
        Said::Pressed(x, y + 40),
    ];
    drag.into_iter().for_each(tell);
    window_manager.tick_runtime_animations().unwrap();
    assert!(matches!(
        std::mem::take(&mut window_manager.canvas_changes)[..],
        [CanvasChange::Placed { window, .. }] if window == away
    ));
    assert!(window_manager.space_rests_far());

    // A press on a picture goes to its window.
    tell(Said::Down(x, y + 40));
    tell(Said::Pressed(x, y + 40));
    window_manager.tick_runtime_animations().unwrap();
    assert!(!window_manager.space_rests_far());
    assert_eq!(
        std::mem::take(&mut window_manager.canvas_changes),
        [CanvasChange::Near { window: away }]
    );
    runs_until(&mut window_manager, |manager| {
        manager.stand_ins.count() == 0 && manager.solid_later.is_empty()
    });
    assert_eq!(layered_alpha(seen), None);
    assert!(!is_unseen(seen) && !is_unseen(away));
    destroyed(&[seen, away, elsewhere]);
}

/// A window of a space that stays far away goes: the others stay so.
#[test]
fn a_space_that_stays_far_away_goes_on_without_a_window_that_went() {
    let _alone = super::super::overview::alone();
    let mut window_manager = WindowManager::new();
    let (seen, away, far) = a_space_from_far_away(&mut window_manager);
    assert!(window_manager.rest_space_far(far.clone(), false));
    destroyed(&[seen]);
    runs_until(&mut window_manager, |manager| {
        manager.stand_ins.count() == 1
    });
    window_manager.tick_runtime_animations().unwrap();
    assert!(window_manager.space_rests_far());
    assert!(!window_manager.overview_holds(seen) && window_manager.overview_holds(away));
    // The overview's key, for another workspace: its own comes up instead,
    // and this one is not taken up again until that is put away.
    let other = shown_window_out_of_sight();
    let area = Rect::new(-28000, -30000, 1600, 900);
    assert!(window_manager.toggle_window_overview(&[other], area));
    assert!(!window_manager.space_rests_far());
    assert!(!window_manager.rest_space_far(far.clone(), false));
    assert!(!window_manager.toggle_window_overview(&[other], area));
    assert!(window_manager.rest_space_far(far, false));
    window_manager.leave_space_far(gevrek_engine::far_view::Leaves::Away);
    runs_until(&mut window_manager, |manager| {
        manager.stand_ins.count() == 0
    });
    assert!(!window_manager.window_overview_is_shown());
    destroyed(&[away, other]);
}

#[test]
fn the_pictures_of_a_space_land_where_the_view_goes() {
    let _alone = super::super::overview::alone();
    let mut window_manager = WindowManager::new();
    let (seen, away, far) = a_space_from_far_away(&mut window_manager);
    assert!(window_manager.toggle_space_overview(far.clone()));
    runs_until(&mut window_manager, |manager| {
        is_shown(away)
            && [seen, away]
                .iter()
                .all(|window| manager.animation_scheduler.rect_target(*window).is_none())
    });
    window_manager.close_window_overview(super::OverviewEnd::Chosen(away));
    // The layout follows at once, as the engine has it: the one chosen
    // is shown in its place, the other is out of view and hidden.
    let place = Rect::new(-29200, -30000, 800, 900);
    window_manager.show_window(away).unwrap();
    window_manager.hide_window(seen).unwrap();
    window_manager
        .apply_animated_rectangles(&[(away, place)], crate::dwm::TransitionScope::Layout)
        .unwrap();
    // The pictures keep to their way, by as much as the view moves.
    assert_eq!(window_manager.stand_ins.count(), 2);
    assert_eq!(
        window_manager.animation_scheduler.rect_target(away),
        Some(place)
    );
    assert_eq!(
        window_manager.animation_scheduler.rect_target(seen),
        Some(Rect::new(-30800, -30000, 800, 900))
    );
    assert!(is_shown(seen), "not hidden before its picture is there");
    runs_until(&mut window_manager, |manager| {
        manager.stand_ins.count() == 0 && manager.solid_later.is_empty() && !is_shown(seen)
    });
    assert!(is_shown(away) && !is_shown(seen));
    assert!(!super::super::hidden_journal::is_hidden(away));
    assert!(super::super::hidden_journal::is_hidden(seen));
    assert_eq!(layered_alpha(away), None);
    assert_eq!(layered_alpha(seen), None);
    assert_eq!(window_manager.get_window_rect(away).unwrap(), place);
    destroyed(&[seen, away]);
}

#[test]
fn a_workspace_that_is_not_to_go_as_pictures_moves_its_windows() {
    let mut window_manager = WindowManager::new();
    window_manager.set_animation_profile(workspace_slide_profile(false, false));
    let coming = shown_window_out_of_sight();
    let tile = Rect::new(-30000, -29000, 500, 300);
    window_manager.batch_move_resize(&[(coming, tile)]).unwrap();
    assert!(window_manager
        .begin_workspace_transition(&[(coming, tile)], 800, 0)
        .unwrap());
    // The window itself was put aside to come in, seen as it is.
    assert!(!window_manager.stand_ins.has(coming));
    assert_ne!(window_manager.get_window_rect(coming).unwrap(), tile);
    assert_eq!(layered_alpha(coming), None);
    assert!(window_manager.effects_resting.is_empty());
    run_animations_out(&mut window_manager);
    assert_eq!(window_manager.get_window_rect(coming).unwrap(), tile);
    // SAFETY: the window this test made, destroyed once.
    unsafe {
        let _ = DestroyWindow(HWND(coming.0 as _));
    }
}

#[test]
fn a_window_that_comes_in_and_is_laid_out_anew_goes_to_its_new_place() {
    let mut window_manager = WindowManager::new();
    window_manager.set_animation_profile(scale_entrance_profile());
    let window = shown_window_out_of_sight();
    let tile = Rect::new(-30000, -30000, 600, 400);
    let new_tile = Rect::new(-30000, -30000, 300, 400);
    window_manager.batch_move_resize(&[(window, tile)]).unwrap();
    assert!(window_manager
        .start_configured_window_enter(window)
        .unwrap());

    window_manager
        .apply_animated_rectangles(&[(window, new_tile)], crate::dwm::TransitionScope::Layout)
        .unwrap();
    // Still a picture; the window itself went to its new place at once.
    assert!(window_manager.stand_ins.has(window));
    assert_eq!(window_manager.get_window_rect(window).unwrap(), new_tile);

    run_animations_out(&mut window_manager);
    assert!(!window_manager.stand_ins.has(window));
    assert_eq!(window_manager.get_window_rect(window).unwrap(), new_tile);
    // Solid again as it was: gevrek's see-through style is gone.
    assert_eq!(layered_alpha(window), None);
    // SAFETY: the window this test made, destroyed once.
    unsafe {
        let _ = DestroyWindow(HWND(window.0 as _));
    }
}

/// A window of a thread that hears its messages. With `stops`, its
/// program stops for good when it is moved (until `GO_ON`).
fn window_of_another_thread(stops: bool) -> WindowHandle {
    use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::*;
    unsafe extern "system" fn stopping(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if message == WM_WINDOWPOSCHANGING {
            while !GO_ON.load(std::sync::atomic::Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        DefWindowProcW(hwnd, message, wparam, lparam)
    }
    let (made, window) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        // SAFETY: a window of this thread's own, which lives as long as
        // the test's process or its thread.
        unsafe {
            let class = windows::core::w!("gevrek stopping test window");
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(stopping),
                lpszClassName: class,
                ..Default::default()
            });
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                if stops {
                    class
                } else {
                    windows::core::w!("STATIC")
                },
                windows::core::w!("gevrek mover test window"),
                WS_POPUP,
                -30000,
                -30000,
                200,
                150,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            made.send(hwnd.0 as isize).unwrap();
            let mut message = MSG::default();
            while GetMessageW(&mut message, None, 0, 0).as_bool() {
                DispatchMessageW(&message);
            }
        }
    });
    WindowHandle(window.recv().unwrap())
}
static GO_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[test]
fn a_program_that_stops_while_it_is_moved_does_not_stop_the_window_manager() {
    let window_manager = WindowManager::new();
    let (stops, goes_on) = (
        window_of_another_thread(true),
        window_of_another_thread(false),
    );
    let (one, other) = (
        Rect::new(-30000, -29000, 300, 200),
        Rect::new(-29000, -29000, 400, 250),
    );
    let started = Instant::now();
    window_manager
        .batch_move_resize(&[(stops, one), (goes_on, other)])
        .unwrap();
    let took = started.elapsed();
    assert!(took < Duration::from_secs(3), "it came back: {took:?}");
    // The next one is not waited for at all: it is known by now.
    let started = Instant::now();
    window_manager
        .batch_move_resize(&[(stops, one), (goes_on, other)])
        .unwrap();
    assert!(started.elapsed() < Duration::from_millis(500));
    let there = |window, place| {
        let deadline = Instant::now() + Duration::from_secs(2);
        while itself_at(window) != place && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(itself_at(window), place);
    };
    there(goes_on, other);
    // And the one that stopped is where it was sent when it goes on.
    GO_ON.store(true, std::sync::atomic::Ordering::Relaxed);
    there(stops, one);
}

/// A layout that takes a while, and no other movement.
fn slow_layout_profile() -> crate::settings::AnimationProfile {
    use crate::settings::{AnimationChannelProfile, AnimationCurve, AnimationProfile};
    AnimationProfile {
        enabled: true,
        layout: AnimationChannelProfile::new(true, 300, AnimationCurve::Linear),
        ..AnimationProfile::default()
    }
}

/// Where a window itself is, whatever stands in for it.
fn itself_at(window: WindowHandle) -> Rect {
    let mut rect = windows::Win32::Foundation::RECT::default();
    // SAFETY: a plain question about a window of the test's own.
    unsafe {
        windows::Win32::UI::WindowsAndMessaging::GetWindowRect(HWND(window.0 as _), &mut rect)
    }
    .unwrap();
    Rect::new(
        rect.left,
        rect.top,
        rect.right - rect.left,
        rect.bottom - rect.top,
    )
}

#[test]
fn a_window_that_is_laid_out_at_another_size_is_sized_once_a_side() {
    let mut window_manager = WindowManager::new();
    window_manager.set_animation_profile(slow_layout_profile());
    let window = shown_window_out_of_sight();
    let small = Rect::new(-30000, -30000, 300, 400);
    let large = Rect::new(-30000, -30000, 600, 400);
    window_manager
        .batch_move_resize(&[(window, small)])
        .unwrap();

    // One that grows has its size at once, and is uncovered; one that
    // shrinks keeps it until it is covered.
    for (from, to) in [(small, large), (large, small)] {
        window_manager
            .apply_animated_rectangles(&[(window, to)], crate::dwm::TransitionScope::Layout)
            .unwrap();
        assert!(window_manager.stand_ins.is_cut(window));
        assert_eq!(window_manager.stand_ins.rect(window), Some(from));
        assert_eq!(window_manager.get_window_rect(window).unwrap(), to);
        std::thread::sleep(Duration::from_millis(60));
        window_manager.tick_runtime_animations().unwrap();
        let picture = window_manager.stand_ins.rect(window).unwrap();
        assert!(picture.width > 300 && picture.width < 600, "{picture:?}");
        assert_eq!(itself_at(window), large, "sized once, not every frame");

        run_animations_out(&mut window_manager);
        assert_eq!(window_manager.stand_ins.count(), 0);
        assert_eq!(itself_at(window), to);
        assert_eq!(layered_alpha(window), None);
    }

    // One that only moves goes itself.
    let beside = Rect::new(-30000, -29000, 300, 400);
    window_manager
        .apply_animated_rectangles(&[(window, beside)], crate::dwm::TransitionScope::Layout)
        .unwrap();
    assert!(!window_manager.stand_ins.has(window));
    run_animations_out(&mut window_manager);
    assert_eq!(itself_at(window), beside);
    // SAFETY: the window this test made, destroyed once.
    unsafe {
        let _ = DestroyWindow(HWND(window.0 as _));
    }
}

#[test]
fn a_window_laid_out_anew_or_hidden_on_its_way_ends_where_it_belongs() {
    let mut window_manager = WindowManager::new();
    window_manager.set_animation_profile(slow_layout_profile());
    let window = shown_window_out_of_sight();
    let layout = crate::dwm::TransitionScope::Layout;
    let first = Rect::new(-30000, -30000, 600, 400);
    let second = Rect::new(-29700, -30000, 300, 400);
    let third = Rect::new(-30000, -30000, 450, 200);
    window_manager
        .batch_move_resize(&[(window, first)])
        .unwrap();
    window_manager
        .apply_animated_rectangles(&[(window, second)], layout)
        .unwrap();
    std::thread::sleep(Duration::from_millis(60));
    window_manager.tick_runtime_animations().unwrap();
    let seen = window_manager.stand_ins.rect(window).unwrap();
    // Another place on the way: the picture turns there from where it
    // is, and the window is never smaller than its picture.
    window_manager
        .apply_animated_rectangles(&[(window, third)], layout)
        .unwrap();
    assert_eq!(window_manager.stand_ins.rect(window), Some(seen));
    assert!(itself_at(window).width >= seen.width && itself_at(window).height >= seen.height);
    assert_eq!(window_manager.get_window_rect(window).unwrap(), third);

    // Hidden on the way: it is not left as large as it was held.
    // SAFETY: plain calls on a window this test made.
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};
        let _ = ShowWindow(HWND(window.0 as _), SW_HIDE);
    }
    window_manager.tick_runtime_animations().unwrap();
    assert!(!window_manager.stand_ins.has(window));
    assert_eq!(itself_at(window), third);
    assert_eq!(layered_alpha(window), None);
    // SAFETY: the window this test made, destroyed once.
    unsafe {
        let _ = DestroyWindow(HWND(window.0 as _));
    }
}

#[test]
fn a_border_that_changes_colour_stays_around_the_picture() {
    let _alone = crate::runtime::test_support::alone_with_the_journal();
    let mut window_manager = WindowManager::new();
    window_manager.set_animation_profile(slow_layout_profile());
    let (window, home) = bordered_test_window(&mut window_manager);
    let info = window_manager.border_windows[&window].clone();
    border_is_seen_once_drawn(&mut window_manager, info.border_hwnd);
    let wider = Rect::new(home.x, home.y, home.width + 300, home.height);
    window_manager
        .apply_animated_rectangles(&[(window, wider)], crate::dwm::TransitionScope::Layout)
        .unwrap();
    std::thread::sleep(Duration::from_millis(60));
    window_manager.tick_runtime_animations().unwrap();
    let picture = window_manager.stand_ins.rect(window).unwrap();
    assert!(picture.width < wider.width);
    window_manager
        .apply_border_visual(window, (1, 2, 3), 255)
        .unwrap();
    let grow = (info.width + info.offset) * 2;
    assert_eq!(
        itself_at(info.border_hwnd).width,
        picture.width + grow,
        "around what is seen"
    );
    run_animations_out(&mut window_manager);
    assert_eq!(itself_at(info.border_hwnd).width, wider.width + grow);
    let _ = window_manager.remove_border(window);
    // SAFETY: the window this test made, destroyed once.
    unsafe {
        let _ = DestroyWindow(HWND(window.0 as _));
    }
}

#[test]
fn a_window_hidden_while_it_comes_in_is_itself_again() {
    let mut window_manager = WindowManager::new();
    window_manager.set_animation_profile(scale_entrance_profile());
    let window = shown_window_out_of_sight();
    let tile = Rect::new(-30000, -30000, 600, 400);
    window_manager.batch_move_resize(&[(window, tile)]).unwrap();
    assert!(window_manager
        .start_configured_window_enter(window)
        .unwrap());

    // SAFETY: plain calls on a window this test made.
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};
        let _ = ShowWindow(HWND(window.0 as _), SW_HIDE);
    }
    window_manager.tick_runtime_animations().unwrap();
    assert!(!window_manager.stand_ins.has(window));
    assert_eq!(layered_alpha(window), None);
    assert_eq!(window_manager.get_window_rect(window).unwrap(), tile);
    run_animations_out(&mut window_manager);
    assert_eq!(window_manager.stand_ins.count(), 0);
    // SAFETY: the window this test made, destroyed once.
    unsafe {
        let _ = DestroyWindow(HWND(window.0 as _));
    }
}

#[test]
fn a_window_that_closed_is_simply_forgotten() {
    let mut window_manager = WindowManager::new();
    let closed = hidden_window();
    // SAFETY: the window this test made, destroyed once.
    unsafe {
        let _ = DestroyWindow(HWND(closed.0 as _));
    }
    let now = Instant::now();
    window_manager.close_checks.insert(
        closed,
        (
            now,
            ExitRestore {
                rect: Rect::new(0, 0, 10, 10),
                alpha: 255,
            },
        ),
    );
    window_manager.undo_cancelled_exits(now);
    assert!(window_manager.close_checks.is_empty());
}
