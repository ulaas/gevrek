use super::*;
use std::time::Instant;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, WINDOW_EX_STYLE, WS_OVERLAPPEDWINDOW,
};

/// A window whose thread stops pumping messages for `stall`, like an app
/// that freezes right after its window appeared (before Windows' own
/// 5 s "Not Responding" detection kicks in).
fn frozen_window(stall: Duration) -> (WindowHandle, std::thread::JoinHandle<()>) {
    let (sender, receiver) = std::sync::mpsc::channel();
    let owner = std::thread::spawn(move || {
        // SAFETY: a plain window of the test's own, made on this thread
        // and destroyed by the test.
        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                windows::core::w!("STATIC"),
                windows::core::w!("gevrek frozen window"),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                300,
                200,
                None,
                None,
                None,
                None,
            )
        }
        .expect("create window");
        sender.send(hwnd.0 as isize).unwrap();
        std::thread::sleep(stall);
        // SAFETY: the window this test made, destroyed once.
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    });
    (WindowHandle(receiver.recv().unwrap()), owner)
}

type Operation = Box<dyn Fn(&mut WindowManager, WindowHandle)>;

#[test]
fn calls_that_wait_on_a_window_never_block_on_a_frozen_one() {
    let operations: Vec<(&str, Operation)> = vec![
        (
            "set_window_alpha",
            Box::new(|wm, w| {
                let _ = wm.set_window_alpha(w, 200);
            }),
        ),
        (
            "focus_window",
            Box::new(|wm, w| {
                let _ = wm.focus_window(w);
            }),
        ),
        (
            "remove_min_max_buttons",
            Box::new(|wm, w| {
                let _ = wm.remove_min_max_buttons(w);
            }),
        ),
        (
            "batch_move_resize",
            Box::new(|wm, w| {
                let _ = wm.batch_move_resize(&[(w, crate::dwm::Rect::new(10, 10, 400, 300))]);
            }),
        ),
    ];
    for (name, operation) in operations {
        let mut window_manager = WindowManager::new();
        let (window, owner) = frozen_window(Duration::from_millis(1500));
        let started = Instant::now();
        operation(&mut window_manager, window);
        let elapsed = started.elapsed();
        owner.join().unwrap();
        assert!(
            elapsed < Duration::from_millis(500),
            "{name} blocked for {elapsed:?} on a frozen window"
        );
    }
}
