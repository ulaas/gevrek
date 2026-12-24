//! Input a program makes up (a remote desktop's) is input: whoever sends
//! it is using the session, which does not lock or go dark meanwhile.
#![cfg(target_os = "linux")]

mod common;

use common::Harness;
use gevrek_model::config::Config;
use smithay::input::keyboard::xkb;
use std::io::Write as _;
use std::os::fd::AsFd as _;
use std::time::{Duration, Instant};
use wayland_client::protocol::{wl_keyboard, wl_pointer};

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

#[test]
fn a_virtual_keyboard_is_someone_using_the_session() {
    let mut harness = Harness::new(Config::new());
    let client = harness.connect();
    harness.open(client, "Typed into", "typed");
    let handle = harness.clients[client].queue.handle();
    let app = &harness.clients[client].app;
    let keyboard = app
        .virtual_keyboards
        .as_ref()
        .expect("virtual keyboards")
        .create_virtual_keyboard(app.seat.as_ref().expect("a seat"), &handle, ());
    let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
    let keymap = xkb::Keymap::new_from_names(
        &context,
        "",
        "",
        "us",
        "",
        None,
        xkb::KEYMAP_COMPILE_NO_FLAGS,
    )
    .expect("a keymap")
    .get_as_string(xkb::KEYMAP_FORMAT_TEXT_V1);
    let path = format!("/dev/shm/gevrek-test-keymap-{}", std::process::id());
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
    // Saying which keys there are is not yet pressing one.
    assert!(!is_activity(&mut harness, || keyboard.keymap(
        wl_keyboard::KeymapFormat::XkbV1 as u32,
        file.as_fd(),
        keymap.len() as u32 + 1,
    )));
    harness.clients[client].app.keys.clear();
    assert!(is_activity(&mut harness, || keyboard.key(0, 30, 1)));
    assert!(is_activity(&mut harness, || keyboard.key(1, 30, 0)));
    // And the keys still arrive.
    assert_eq!(
        harness.clients[client].app.keys,
        vec![(30, true), (30, false)]
    );
}
