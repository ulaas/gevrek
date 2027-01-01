use super::{WindowHandle, WindowInfo, WindowManager};
use crate::dwm::WindowEvent;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, SetWindowTextW, WINDOW_EX_STYLE, WINDOW_STYLE,
};

struct HiddenWindow(WindowHandle);

impl HiddenWindow {
    fn create() -> Self {
        // SAFETY: a plain window of the test's own, made on this thread
        // and destroyed by the test.
        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                windows::core::w!("STATIC"),
                windows::core::w!("gevrek registry test"),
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
        Self(WindowHandle(hwnd.0 as isize))
    }

    fn destroy(&self) {
        // SAFETY: the window this test made, destroyed once.
        unsafe {
            let _ = DestroyWindow(HWND(self.0 .0 as _));
        }
    }
}

impl Drop for HiddenWindow {
    fn drop(&mut self) {
        self.destroy();
    }
}

fn register(window_manager: &mut WindowManager, handle: WindowHandle, title: &str) {
    window_manager.windows.insert(
        handle,
        WindowInfo {
            handle,
            title: title.to_string(),
            x: 0,
            y: 0,
            width: 10,
            height: 10,
            is_visible: false,
            is_minimized: false,
            is_maximized: false,
        },
    );
}

#[test]
fn a_title_change_updates_only_that_windows_title() {
    let mut window_manager = WindowManager::new();
    let window = HiddenWindow::create();
    register(&mut window_manager, window.0, "old title");

    // SAFETY: plain calls on a window this test made.
    unsafe {
        SetWindowTextW(HWND(window.0 .0 as _), windows::core::w!("new title")).unwrap();
    }
    window_manager.apply_window_event(&WindowEvent::MetadataChanged(window.0));
    assert_eq!(
        window_manager.get_window_info(window.0).unwrap().title,
        "new title"
    );
}

#[test]
fn ineligible_windows_are_not_admitted_by_events() {
    let mut window_manager = WindowManager::new();
    // Never shown, so it fails the same filter the enumeration uses.
    let window = HiddenWindow::create();
    window_manager.apply_window_event(&WindowEvent::Created(window.0));
    window_manager.apply_window_event(&WindowEvent::MetadataChanged(window.0));
    assert!(window_manager.get_window_info(window.0).is_none());
}

#[test]
fn hidden_windows_survive_pruning_and_dead_ones_do_not() {
    let mut window_manager = WindowManager::new();
    let hidden = HiddenWindow::create();
    let dead = HiddenWindow::create();
    register(&mut window_manager, hidden.0, "on another workspace");
    register(
        &mut window_manager,
        dead.0,
        "closed while events were missed",
    );
    dead.destroy();

    assert_eq!(window_manager.prune_dead_windows(), 1);
    assert!(window_manager.get_window_info(hidden.0).is_some());
    assert!(window_manager.get_window_info(dead.0).is_none());
}

#[test]
fn destroy_events_forget_the_window_and_its_identity() {
    let mut window_manager = WindowManager::new();
    let window = HiddenWindow::create();
    register(&mut window_manager, window.0, "short lived");
    assert_eq!(window_manager.get_window_class(window.0), "Static");
    assert!(window_manager.identities.borrow().contains_key(&window.0));

    window_manager.apply_window_event(&WindowEvent::Destroyed(window.0));
    assert!(window_manager.get_window_info(window.0).is_none());
    assert!(!window_manager.identities.borrow().contains_key(&window.0));
}

#[test]
fn identity_is_resolved_once_and_names_this_process() {
    let window_manager = WindowManager::new();
    let window = HiddenWindow::create();
    let identity = window_manager.window_identity(window.0);
    assert_eq!(identity.pid, std::process::id());
    let exe = std::env::current_exe().unwrap();
    assert!(
        identity.path.eq_ignore_ascii_case(&exe.to_string_lossy()),
        "{} vs {}",
        identity.path,
        exe.display()
    );
    assert_eq!(window_manager.window_identity(window.0), identity);
    assert_eq!(window_manager.identities.borrow().len(), 1);
}
