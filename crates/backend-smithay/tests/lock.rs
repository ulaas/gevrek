//! The session's lock: who may lock, and who may unlock. Real clients in
//! the test's own process ask for the lock as a lock screen does.
#![cfg(target_os = "linux")]

mod common;

use common::Harness;
use gevrek_model::config::Config;

#[test]
fn a_locked_session_is_locked_by_one_program_and_only_that_one_unlocks_it() {
    let mut harness = Harness::new(Config::new());
    let locker = harness.connect();
    let other = harness.connect();
    assert_eq!(harness.lock(locker), Some(true));
    assert!(harness.state.locked);
    // Another program asks for the lock of the locked session: it is told
    // no (finished), has nothing to unlock with, and the session stays
    // locked. (It was told yes, and its unlocking unlocked the session
    // without a password.)
    assert_eq!(harness.lock(other), Some(false));
    harness.clients[other]
        .app
        .lock
        .take()
        .expect("its lock")
        .destroy();
    harness.pump();
    assert!(harness.state.locked);
    // The one that locked unlocks.
    harness.unlock(locker);
    assert!(!harness.state.locked);
}

#[test]
fn a_lock_screen_that_is_gone_can_be_replaced_by_another() {
    let mut harness = Harness::new(Config::new());
    let locker = harness.connect();
    let other = harness.connect();
    assert_eq!(harness.lock(locker), Some(true));
    // The lock screen ends without unlocking (a fault): the session stays
    // locked, and another program may lock in its place, so that it can be
    // unlocked at all.
    let gone = harness.clients.remove(locker);
    drop(gone);
    harness.pump();
    assert!(harness.state.locked);
    let other = if other > locker { other - 1 } else { other };
    assert_eq!(harness.lock(other), Some(true));
    harness.unlock(other);
    assert!(!harness.state.locked);
}

#[test]
fn the_login_begins_with_the_splashs_mark_and_its_pointer_is_there_only_while_used() {
    use std::time::{Duration, Instant};
    let mut config = Config::new();
    // (As short as these changes may be.)
    config.desktop.animations.session.duration_ms = 100;
    let mut harness = Harness::new(config);
    harness.state.ends_with_program = true;
    harness.state.begin_in_black();
    harness.state.keep_the_pointer_away();
    // Before the login is there: the mark on the black, no pointer, and
    // moving the pointer does not bring its picture.
    assert!(harness.state.splash_mark_is_there());
    assert!(!harness.state.pointer_is_there());
    let login = harness.connect();
    assert_eq!(harness.lock(login), Some(true));
    harness.state.tick_lock_change();
    assert!(harness.state.splash_mark_is_there());
    harness.state.pointer_moved((300.0, 300.0).into(), 0);
    assert!(!harness.state.pointer_is_there());
    // The login comes out of the black (this one has no picture: it is
    // not waited for longer than two and a half seconds), and the mark
    // goes with the black.
    let since = Instant::now();
    while harness.state.splash_mark_is_there() {
        assert!(since.elapsed() < Duration::from_secs(10), "the mark stayed");
        std::thread::sleep(Duration::from_millis(20));
        harness.state.tick_lock_change();
    }
    // (The rest of its coming, less than a fifth of a second here: a
    // pointer moved meanwhile is not shown either.)
    harness.state.pointer_moved((310.0, 300.0).into(), 0);
    assert!(!harness.state.pointer_is_there());
    for _ in 0..15 {
        std::thread::sleep(Duration::from_millis(20));
        harness.state.tick_lock_change();
    }
    // The login is there, and still no pointer: not until it is used.
    assert!(!harness.state.pointer_is_there());
    harness.state.pointer_moved((320.0, 300.0).into(), 0);
    assert!(harness.state.pointer_is_there());
    // It stays while the pointer is used, and goes when it has rested.
    let now = Instant::now();
    harness.state.tick_shy_pointer(now + Duration::from_secs(9));
    assert!(harness.state.pointer_is_there());
    harness
        .state
        .tick_shy_pointer(now + Duration::from_secs(11));
    assert!(!harness.state.pointer_is_there());
    harness.state.pointer_button(0x110, true, 0);
    harness.state.pointer_button(0x110, false, 0);
    assert!(harness.state.pointer_is_there());
}

#[test]
fn a_desktops_pointer_is_always_there() {
    let harness = Harness::new(Config::new());
    assert!(harness.state.pointer_is_there());
    assert!(!harness.state.splash_mark_is_there());
}
