//! Clients that come and go by the hundred leave nothing behind in the
//! compositor: every piece of memory it holds and every file it has open is
//! counted, before and after. (A program of its own, for what it counts is
//! the whole program's.)
#![cfg(target_os = "linux")]

mod common;

use common::Harness;
use gevrek_model::config::Config;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicIsize, Ordering};

/// The system's own memory, counted.
struct Counted;

static PIECES: AtomicIsize = AtomicIsize::new(0);
static BYTES: AtomicIsize = AtomicIsize::new(0);

// SAFETY: handed on to the system's allocator as it came; counted beside it.
unsafe impl GlobalAlloc for Counted {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        PIECES.fetch_add(1, Ordering::Relaxed);
        BYTES.fetch_add(layout.size() as isize, Ordering::Relaxed);
        // SAFETY: as it was asked of this.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, memory: *mut u8, layout: Layout) {
        PIECES.fetch_sub(1, Ordering::Relaxed);
        BYTES.fetch_sub(layout.size() as isize, Ordering::Relaxed);
        // SAFETY: as it was asked of this.
        unsafe { System.dealloc(memory, layout) }
    }
}

#[global_allocator]
static MEMORY: Counted = Counted;

#[derive(Debug, Clone, Copy)]
struct Held {
    pieces: isize,
    bytes: isize,
    files: usize,
}

fn held() -> Held {
    let files = std::fs::read_dir("/proc/self/fd").map_or(0, |list| list.count());
    Held {
        pieces: PIECES.load(Ordering::Relaxed),
        bytes: BYTES.load(Ordering::Relaxed),
        files,
    }
}

/// What a client does in its life, one kind after the other.
fn a_life(harness: &mut Harness, round: usize) {
    let client = harness.connect();
    let handle = harness.clients[client].queue.handle();
    match round % 5 {
        // Two windows, closed as they should be.
        0 => {
            let (first, _) = harness.open(client, "One", "one");
            let (second, _) = harness.open(client, "Two", "two");
            harness.clients[client].app.close(first);
            harness.clients[client].app.close(second);
            harness.pump();
        }
        // A window whose program ends with it open.
        1 => {
            harness.open(client, "Gone", "gone");
        }
        // A panel.
        2 => {
            let bar = harness.clients[client].app.open_bar(&handle, 30);
            harness.pump();
            if round.is_multiple_of(2) {
                harness.clients[client].app.close_bar(bar);
                harness.pump();
            }
        }
        // A window and its dialog.
        3 => {
            let (window, _) = harness.open(client, "Parent", "parent");
            harness.open_dialog(client, "Dialog", "parent", window);
        }
        // Somebody who reads the workspaces, with a made-up keyboard.
        _ => {
            harness.watch_workspaces(client);
            let app = &harness.clients[client].app;
            let keyboards = app.virtual_keyboards.as_ref().expect("virtual keyboards");
            keyboards.create_virtual_keyboard(app.seat.as_ref().expect("a seat"), &handle, ());
            harness.pump();
        }
    }
    // The program ends.
    harness.clients.clear();
    harness.pump();
    harness.finish_transitions();
    harness.pump();
}

#[test]
fn clients_that_come_and_go_leave_nothing_behind() {
    let mut harness = Harness::new(Config::new());
    // (What is made once and kept, and lists that grew as long as they get.)
    for round in 0..100 {
        a_life(&mut harness, round);
    }
    let before = held();
    const MORE: usize = 500;
    for round in 0..MORE {
        a_life(&mut harness, round);
    }
    let after = held();
    println!("{before:?}\n{after:?}");
    // (One kind of client that left its file would have left a hundred. A
    // thread beside this one may have one open just now.)
    assert!(
        after.files <= before.files + 2,
        "{} files left open",
        after.files - before.files
    );
    // (Less than a piece for every tenth client: nothing of each.)
    let pieces = after.pieces - before.pieces;
    assert!(
        pieces < MORE as isize / 10,
        "{pieces} pieces left by {MORE} clients"
    );
    let bytes = after.bytes - before.bytes;
    assert!(bytes < 32 * 1024, "{bytes} bytes left by {MORE} clients");
}
