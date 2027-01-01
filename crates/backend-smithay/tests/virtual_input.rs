//! Input a program makes up (a remote desktop's) is input: whoever sends
//! it is using the session, which does not lock or go dark meanwhile.
#![cfg(target_os = "linux")]

mod common;

use common::Harness;
use gevrek_host::wm::commands::Commands as _;
use gevrek_model::command::DispatchCommand;
use gevrek_model::config::Config;
use gevrek_model::settings::{BindingProfile, BindingTrigger};
use smithay::input::keyboard::xkb;
use std::io::Write as _;
use std::os::fd::AsFd as _;
use std::time::{Duration, Instant};
use wayland_client::protocol::{wl_keyboard, wl_pointer};
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1;

/// Whether what `send` does counts as someone using the session: it
/// switches displays on that have been off for a while.
fn is_activity(harness: &mut Harness, send: impl FnOnce()) -> bool {
    harness.state.displays_off = Some(Instant::now() - Duration::from_secs(5));
    send();
    harness.pump();
    harness.state.displays_off.is_none()
}

#[test]
fn a_virtual_pointer_is_someone_using_the_session() {
    let mut harness = Harness::new(Config::new());
    let client = harness.connect();
    let handle = harness.clients[client].queue.handle();
    let pointer = harness.clients[client]
        .app
        .virtual_pointers
        .as_ref()
        .expect("virtual pointers")
        .create_virtual_pointer(None, &handle, ());
    harness.pump();
    assert!(is_activity(&mut harness, || pointer.motion(0, 5.0, 5.0)));
    assert!(is_activity(&mut harness, || pointer
        .motion_absolute(0, 10, 10, 100, 100)));
    assert!(is_activity(&mut harness, || pointer.button(
        0,
        0x110,
        wl_pointer::ButtonState::Pressed
    )));
    assert!(is_activity(&mut harness, || {
        pointer.axis(0, wl_pointer::Axis::VerticalScroll, 15.0);
        pointer.frame();
    }));
    // The end of a group in which nothing happened is not input.
    assert!(!is_activity(&mut harness, || pointer.frame()));
}

fn made_up_keyboard(harness: &Harness, client: usize) -> ZwpVirtualKeyboardV1 {
    let handle = harness.clients[client].queue.handle();
    let app = &harness.clients[client].app;
    app.virtual_keyboards
        .as_ref()
        .expect("virtual keyboards")
        .create_virtual_keyboard(app.seat.as_ref().expect("a seat"), &handle, ())
}

fn send_layout(keyboard: &ZwpVirtualKeyboardV1, layout: &str) {
    static FILES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
    let keymap = xkb::Keymap::new_from_names(
        &context,
        "",
        "",
        layout,
        "",
        None,
        xkb::KEYMAP_COMPILE_NO_FLAGS,
    )
    .expect("a keymap")
    .get_as_string(xkb::KEYMAP_FORMAT_TEXT_V1);
    let path = format!(
        "/dev/shm/gevrek-test-keymap-{}-{}",
        std::process::id(),
        FILES.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    );
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open(&path)
        .expect("keymap file");
    let _ = std::fs::remove_file(&path);
    file.write_all(keymap.as_bytes()).expect("keymap written");
    file.write_all(&[0]).expect("keymap ended");
    keyboard.keymap(
        wl_keyboard::KeymapFormat::XkbV1 as u32,
        file.as_fd(),
        keymap.len() as u32 + 1,
    );
}

#[test]
fn a_virtual_keyboard_is_someone_using_the_session() {
    let mut harness = Harness::new(Config::new());
    let client = harness.connect();
    harness.open(client, "Typed into", "typed");
    let keyboard = made_up_keyboard(&harness, client);
    // Saying which keys there are is not yet pressing one.
    assert!(!is_activity(&mut harness, || send_layout(&keyboard, "us")));
    harness.clients[client].app.keys.clear();
    assert!(is_activity(&mut harness, || keyboard.key(0, 30, 1)));
    assert!(is_activity(&mut harness, || keyboard.key(1, 30, 0)));
    // And the keys still arrive.
    assert_eq!(
        harness.clients[client].app.keys,
        vec![(30, true), (30, false)]
    );
}

/// A layout whose file is shorter than is said, cut short after it was sent,
/// or no file at all: the compositor goes on, and the layout of before stays.
/// (It was mapped: reading past its end is a signal that ends the program.)
#[test]
fn a_layout_that_is_not_there_ends_nothing() {
    let mut harness = Harness::new(Config::new());
    let client = harness.connect();
    harness.open(client, "Typed into", "typed");
    let keyboard = made_up_keyboard(&harness, client);
    send_layout(&keyboard, "us");
    let kind = wl_keyboard::KeymapFormat::XkbV1 as u32;
    let empty = tempfile_of(b"");
    for size in [1, 4096, 1 << 20, u32::MAX] {
        keyboard.keymap(kind, empty.as_fd(), size);
        harness.pump();
    }
    let words = tempfile_of(&[b'x'; 9000]);
    keyboard.keymap(kind, words.as_fd(), 9000);
    words.set_len(0).expect("cut short");
    harness.pump();
    let (end, _other) = std::io::pipe().expect("a pipe");
    keyboard.keymap(kind, end.as_fd(), 100);
    harness.pump();
    harness.clients[client].app.keys.clear();
    keyboard.key(0, KEY_A, 1);
    keyboard.key(1, KEY_A, 0);
    harness.pump();
    assert_eq!(
        harness.clients[client].app.keys,
        vec![(KEY_A, true), (KEY_A, false)]
    );
}

/// A file without a name, with this in it.
fn tempfile_of(bytes: &[u8]) -> std::fs::File {
    let path = format!(
        "/dev/shm/gevrek-test-file-{}-{}",
        std::process::id(),
        bytes.len()
    );
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open(&path)
        .expect("a file");
    let _ = std::fs::remove_file(&path);
    file.write_all(bytes).expect("written");
    file
}

// evdev key codes (linux/input-event-codes.h).
const KEY_Q: u32 = 16;
const KEY_A: u32 = 30;
const KEY_LEFTALT: u32 = 56;
/// Alt, as the layouts here count modifiers (Mod1).
const ALT: u32 = 1 << 3;

/// A session where Alt and `key` closes the window, a window that has the
/// keyboard, and a made-up keyboard with `layout`.
fn session(
    key: &str,
    trigger: BindingTrigger,
    layout: &str,
) -> (Harness, usize, usize, ZwpVirtualKeyboardV1) {
    let mut config = Config::new();
    config.desktop.bindings = vec![BindingProfile {
        name: "test".to_string(),
        key: key.to_string(),
        alt: true,
        win: false,
        trigger,
        command: DispatchCommand::CloseActive,
        ..BindingProfile::default()
    }];
    let mut harness = Harness::new(config);
    let client = harness.connect();
    let (window, _) = harness.open(client, "Typed into", "typed");
    let keyboard = made_up_keyboard(&harness, client);
    send_layout(&keyboard, layout);
    harness.pump();
    harness.clients[client].app.keys.clear();
    (harness, client, window, keyboard)
}

/// Alt goes down, as wayvnc says it: the key, then the modifiers.
fn alt_down(keyboard: &ZwpVirtualKeyboardV1) {
    keyboard.key(0, KEY_LEFTALT, 1);
    keyboard.modifiers(ALT, 0, 0, 0);
}

fn alt_up(keyboard: &ZwpVirtualKeyboardV1) {
    keyboard.key(0, KEY_LEFTALT, 0);
    keyboard.modifiers(0, 0, 0, 0);
}

/// Whether the window was asked to close, once it had the time to go.
fn close_requested(harness: &mut Harness, client: usize, window: usize) -> bool {
    harness.pump();
    harness.finish_transitions();
    harness.clients[client].app.windows[window].close_requested
}

#[test]
fn a_virtual_key_runs_its_binding_and_is_kept_from_the_client() {
    let (mut harness, client, window, keyboard) = session("Q", BindingTrigger::Press, "us");
    // Without the modifier it is a letter like any other.
    keyboard.key(0, KEY_Q, 1);
    keyboard.key(0, KEY_Q, 0);
    assert!(!close_requested(&mut harness, client, window));
    assert_eq!(
        harness.clients[client].app.keys,
        [(KEY_Q, true), (KEY_Q, false)]
    );

    harness.clients[client].app.keys.clear();
    alt_down(&keyboard);
    keyboard.key(0, KEY_Q, 1);
    assert!(close_requested(&mut harness, client, window));
    // A program that repeats the held key does not run it again, and
    // whichever key is let go first, the client sees nothing of Q.
    harness.clients[client].app.windows[window].close_requested = false;
    keyboard.key(0, KEY_Q, 1);
    alt_up(&keyboard);
    keyboard.key(0, KEY_Q, 0);
    assert!(!close_requested(&mut harness, client, window));
    assert_eq!(
        harness.clients[client].app.keys,
        [(KEY_LEFTALT, true), (KEY_LEFTALT, false)]
    );
}

#[test]
fn a_virtual_key_is_named_by_its_own_keyboards_layout() {
    // French has A where the session's layout has Q.
    let (mut harness, client, window, keyboard) = session("A", BindingTrigger::Press, "fr");
    alt_down(&keyboard);
    keyboard.key(0, KEY_A, 1);
    keyboard.key(0, KEY_A, 0);
    assert!(!close_requested(&mut harness, client, window));
    keyboard.key(0, KEY_Q, 1);
    keyboard.key(0, KEY_Q, 0);
    assert!(close_requested(&mut harness, client, window));
}

#[test]
fn a_virtual_key_runs_no_binding_while_the_session_is_locked() {
    let (mut harness, client, window, keyboard) = session("Q", BindingTrigger::Press, "us");
    let locker = harness.connect();
    assert_eq!(harness.lock(locker), Some(true));
    alt_down(&keyboard);
    keyboard.key(0, KEY_Q, 1);
    keyboard.key(0, KEY_Q, 0);
    alt_up(&keyboard);
    assert!(!close_requested(&mut harness, client, window));

    harness.unlock(locker);
    harness.pump();
    alt_down(&keyboard);
    keyboard.key(0, KEY_Q, 1);
    assert!(close_requested(&mut harness, client, window));
}

#[test]
fn a_virtual_key_held_repeats_until_its_keyboard_is_gone() {
    let (mut harness, client, window, keyboard) = session("Q", BindingTrigger::Repeat, "us");
    alt_down(&keyboard);
    keyboard.key(0, KEY_Q, 1);
    harness.pump();
    let start = Instant::now();
    harness.state.tick_held(start + Duration::from_secs(1));
    assert!(close_requested(&mut harness, client, window));

    // The connection of a remote desktop breaks with the key down.
    harness.clients[client].app.windows[window].close_requested = false;
    keyboard.destroy();
    harness.pump();
    harness.state.tick_held(start + Duration::from_secs(2));
    assert!(!close_requested(&mut harness, client, window));
    assert!(harness.state.held.is_empty());
    assert!(harness.state.suppressed_keys.is_empty());
}

#[test]
fn an_input_methods_keys_are_not_looked_at_a_second_time() {
    // It hands back what the real keyboard typed, which bindings have seen.
    let (mut harness, client, window, keyboard) = session("Q", BindingTrigger::Press, "us");
    let handle = harness.clients[client].queue.handle();
    let app = &harness.clients[client].app;
    let _method = app
        .input_methods
        .as_ref()
        .expect("input methods")
        .get_input_method(app.seat.as_ref().expect("a seat"), &handle, ());
    alt_down(&keyboard);
    keyboard.key(0, KEY_Q, 1);
    keyboard.key(0, KEY_Q, 0);
    assert!(!close_requested(&mut harness, client, window));
    assert_eq!(
        harness.clients[client].app.keys,
        [(KEY_LEFTALT, true), (KEY_Q, true), (KEY_Q, false)]
    );
}

/// Super on a made-up keyboard and the buttons of a made-up pointer, as a
/// remote desktop (wayvnc) sends them, move and resize a window as those of
/// real devices do; and a Super whose connection broke is not held.
#[test]
fn a_window_is_dragged_with_a_made_up_super_and_pointer() {
    const KEY_LEFTMETA: u32 = 125;
    /// Super, as the layouts here count modifiers (Mod4).
    const SUPER: u32 = 1 << 6;
    const LEFT: u32 = 0x110;
    const RIGHT: u32 = 0x111;
    use wl_pointer::ButtonState::{Pressed, Released};

    let mut harness = Harness::new(Config::new());
    let client = harness.connect();
    let (_, window) = harness.open(client, "note", "org.test.note");
    harness
        .state
        .run_command(DispatchCommand::ToggleFloating)
        .expect("float");
    harness.pump();
    harness.finish_transitions();
    let keyboard = made_up_keyboard(&harness, client);
    send_layout(&keyboard, "us");
    let handle = harness.clients[client].queue.handle();
    let pointer = harness.clients[client]
        .app
        .virtual_pointers
        .as_ref()
        .expect("virtual pointers")
        .create_virtual_pointer(None, &handle, ());
    harness.pump();
    let before = harness.rect(window);

    // Without Super the button is the program's.
    let grab = (f64::from(before.x + 30), f64::from(before.y + 30));
    harness.state.pointer_moved(grab.into(), 0);
    pointer.button(0, LEFT, Pressed);
    harness.pump();
    assert!(harness.state.drag.is_none());
    pointer.button(0, LEFT, Released);
    harness.pump();

    keyboard.key(0, KEY_LEFTMETA, 1);
    keyboard.modifiers(SUPER, 0, 0, 0);
    pointer.button(0, LEFT, Pressed);
    harness.pump();
    assert!(harness.state.drag.is_some(), "Super and the left button");
    pointer.motion(0, 100.0, 50.0);
    pointer.button(0, LEFT, Released);
    harness.pump();
    assert!(harness.state.drag.is_none());
    let moved = harness.rect(window);
    assert_eq!((moved.x, moved.y), (before.x + 100, before.y + 50));
    assert_eq!((moved.width, moved.height), (before.width, before.height));

    // The right button resizes from the nearest corner, here the top left:
    // the bottom right stays.
    let corner = (f64::from(moved.x + 20), f64::from(moved.y + 20));
    harness.state.pointer_moved(corner.into(), 0);
    pointer.button(0, RIGHT, Pressed);
    pointer.motion(0, 60.0, 40.0);
    pointer.button(0, RIGHT, Released);
    harness.pump();
    let resized = harness.rect(window);
    assert_eq!((resized.x, resized.y), (moved.x + 60, moved.y + 40));
    assert_eq!(
        (resized.width, resized.height),
        (moved.width - 60, moved.height - 40)
    );

    // The keyboard goes with Super down: a click is a click again.
    keyboard.destroy();
    harness.pump();
    pointer.button(0, LEFT, Pressed);
    harness.pump();
    assert!(harness.state.drag.is_none(), "nothing holds Super any more");
    pointer.button(0, LEFT, Released);
    harness.pump();
}
