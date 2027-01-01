//! A viewer and the server's sessions, on a line within this machine: what
//! arrives is what was shown, in every encoding and format.

#![cfg(any(windows, target_os = "linux"))]

mod viewer;

use gevrek_remote::screen::{Layout, Move, Placed, Rect, Screen, Shape, Surface};
use gevrek_remote::security::{let_in, Identity, Rules, WrongPassword};
use gevrek_remote::session::{serve, Manners, View};
use gevrek_remote::{line, Input, Key};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use viewer::*;

const PASSWORD: &str = "a good password";
type Heard = Arc<Mutex<Vec<String>>>;

struct Hands(Heard);

impl Hands {
    fn note(&self, what: String) {
        self.0.lock().unwrap().push(what);
    }
}
impl Input for Hands {
    fn key(&mut self, key: Key, down: bool) {
        self.note(format!("key {:#x} {:?} {down}", key.sym, key.code));
    }
    fn point(&mut self, _: &Layout, x: i32, y: i32) {
        self.note(format!("point {x} {y}"));
    }
    fn button(&mut self, button: u8, down: bool) {
        self.note(format!("button {button} {down}"));
    }
    fn copy(&mut self, text: &str) {
        self.note(format!("copy {text}"));
    }
    fn let_go(&mut self) {}
}
impl Drop for Hands {
    fn drop(&mut self) {
        self.note("gone".to_string());
    }
}

struct Server {
    screen: Arc<Screen>,
    manners: Arc<Mutex<Manners>>,
    heard: Heard,
    address: String,
}

/// Two displays beside each other, the second lower.
fn displays() -> Vec<Placed> {
    let display = |name: &str, x, y, width, height| Placed {
        x,
        y,
        surface: Arc::new(Surface::new(name, width, height)),
    };
    vec![
        display("ONE", 0, 0, 300, 200),
        display("TWO", 300, 40, 200, 230),
    ]
}

fn server(view: View) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let server = Server {
        screen: Arc::default(),
        manners: Arc::new(Mutex::new(Manners {
            view_only: false,
            clipboard: true,
            max_fps: 240,
        })),
        heard: Arc::default(),
        address: listener.local_addr().unwrap().to_string(),
    };
    server.screen.set_displays(displays());
    let (certificate, key) = Identity::make().unwrap();
    let identity = Arc::new(Identity::of(certificate, key).unwrap());
    let (screen, manners, heard) = (
        Arc::clone(&server.screen),
        Arc::clone(&server.manners),
        Arc::clone(&server.heard),
    );
    std::thread::spawn(move || {
        for socket in listener.incoming() {
            let (screen, manners, heard) = (
                Arc::clone(&screen),
                Arc::clone(&manners),
                Arc::clone(&heard),
            );
            let (identity, view) = (Arc::clone(&identity), view.clone());
            std::thread::spawn(move || {
                let (mut reader, mut writer) = line::halves(socket.unwrap()).unwrap();
                let rules = Rules {
                    identity: &identity,
                    allow_unencrypted: true,
                    client: &|_| None,
                    pair: &|_| None,
                    admit: &|_, _| Ok(()),
                    password: PASSWORD,
                };
                match let_in(&mut reader, &mut writer, &rules) {
                    Ok(_) => {
                        let hands = Box::new(Hands(heard));
                        serve(reader, writer, screen, view, manners, hands).unwrap();
                    }
                    Err(error) => assert!(error.is::<WrongPassword>(), "{error:#}"),
                }
            });
        }
    });
    server
}

/// A picture with something of everything: plain ground, two colours, a
/// few, many, and what is as good as noise.
fn picture(width: i32, height: i32, seed: u32) -> Vec<u8> {
    let mut noise = seed | 1;
    let mut out = Vec::new();
    for y in 0..height {
        for x in 0..width {
            noise ^= noise << 13;
            noise ^= noise >> 17;
            noise ^= noise << 5;
            let pixel: u32 = match (x / 40 + y / 40 + seed as i32) % 6 {
                0 => 0x0020_3040,
                1 if (x * y) % 7 == 0 => 0x00ff_ffff,
                1 => 0x0010_1010,
                2 => 0x0001_0203 * (x as u32 % 5) + 0x0050_0000,
                3 => 0x0002_0000 * (x as u32 % 100) + y as u32 % 3,
                4 => ((x as u32 * 3 % 256) << 16) | ((y as u32 * 2 % 256) << 8) | 0x40,
                _ => noise & 0x00ff_ffff,
            };
            // (What is in the fourth byte is nobody's business.)
            out.extend((pixel | noise << 24).to_le_bytes());
        }
    }
    out
}

fn show(placed: &Placed, bytes: &[u8]) {
    let surface = &placed.surface;
    surface.show(bytes, surface.width as usize * 4, &[], &[surface.whole()]);
}

/// How far the viewer's picture is from what was shown, at its worst pixel.
fn worst(viewer: &Viewer, at: (i32, i32), size: (i32, i32), bytes: &[u8]) -> u32 {
    let mut worst = 0;
    for y in 0..size.1 {
        for x in 0..size.0 {
            let start = ((y * size.0 + x) * 4) as usize;
            let shown = u32::from_le_bytes(bytes[start..start + 4].try_into().unwrap());
            let seen = viewer.pixels[(y + at.1) as usize * viewer.width + (x + at.0) as usize];
            for shift in [0, 8, 16] {
                worst = worst.max((shown >> shift & 0xff).abs_diff(seen >> shift & 0xff));
            }
        }
    }
    worst
}

fn settled(viewer: &mut Viewer) {
    // (Until nothing came for a while: also what was rough is exact then.)
    while viewer.next(Duration::from_millis(900)).unwrap().is_some() {}
}

fn pictures_arrive(how: SignIn, format: Format, encodings: &[i32], allowed: u32) {
    let server = server(View::All);
    let placed = server.screen.layout().displays;
    let mut viewer = Viewer::connect(&server.address, PASSWORD, how).unwrap();
    assert_eq!((viewer.width, viewer.height), (500, 270));
    viewer.set_format(format).unwrap();
    viewer.can(encodings).unwrap();
    for round in 1..=4u32 {
        let shown: Vec<Vec<u8>> = placed
            .iter()
            .map(|one| picture(one.surface.width, one.surface.height, round))
            .collect();
        for (one, bytes) in placed.iter().zip(&shown) {
            show(one, bytes);
        }
        server.screen.ring();
        viewer.ask(round > 1).unwrap();
        let began = Instant::now();
        loop {
            while let Some(event) = viewer.next(Duration::from_millis(700)).unwrap() {
                if matches!(event, Event::Update(_)) {
                    viewer.ask(true).unwrap();
                }
            }
            let far: Vec<u32> = placed
                .iter()
                .zip(&shown)
                .map(|(one, bytes)| {
                    let size = (one.surface.width, one.surface.height);
                    worst(&viewer, (one.x, one.y), size, bytes)
                })
                .collect();
            if far.iter().all(|far| *far <= allowed) {
                break;
            }
            assert!(began.elapsed() < Duration::from_secs(10), "{far:?}");
        }
    }
}

#[test]
fn tight_arrives_encrypted() {
    pictures_arrive(SignIn::Encrypted, TRUE, &[TIGHT, COPY], 0);
}
#[test]
fn tight_with_jpeg_is_exact_in_the_end() {
    pictures_arrive(SignIn::Encrypted, TRUE, &[TIGHT, COPY, QUALITY_0 + 8], 0);
}
#[test]
fn zrle_arrives() {
    pictures_arrive(SignIn::EncryptedOld, TRUE, &[ZRLE, COPY], 0);
}
#[test]
fn raw_arrives() {
    pictures_arrive(SignIn::Old, TRUE, &[], 0);
}
#[test]
fn sixteen_bits_arrive() {
    pictures_arrive(SignIn::Old, SIXTEEN, &[TIGHT], 5);
    pictures_arrive(SignIn::Old, SIXTEEN, &[ZRLE], 5);
}
#[test]
fn eight_bits_arrive() {
    pictures_arrive(SignIn::Old, EIGHT, &[TIGHT, QUALITY_0 + 5], 43);
    pictures_arrive(SignIn::Old, EIGHT, &[ZRLE], 43);
}

#[test]
fn a_wrong_password_is_told_so() {
    let server = server(View::All);
    for how in [SignIn::Encrypted, SignIn::EncryptedOld, SignIn::Old] {
        let error = Viewer::connect(&server.address, "something else", how)
            .err()
            .expect("it is not let in");
        assert_eq!(error.to_string(), "The password is wrong");
    }
}

/// Everything TigerVNC says it can.
const ALL: [i32; 13] = [
    TIGHT,
    COPY,
    ZRLE,
    DESKTOP_SIZE,
    SCREENS,
    CURSOR_ALPHA,
    CURSOR,
    KEY_CODES,
    DESKTOP_NAME,
    FENCE,
    CONTINUOUS,
    POINTER_PLACE,
    CLIPBOARD,
];

#[test]
fn a_viewer_that_can_is_sent_pictures_without_asking() {
    let server = server(View::All);
    let placed = server.screen.layout().displays;
    let mut viewer = Viewer::connect(&server.address, PASSWORD, SignIn::Encrypted).unwrap();
    viewer.can(&ALL).unwrap();
    viewer.ask(false).unwrap();
    viewer
        .until("the word that it can be done", |_, event| {
            *event == Event::ContinuousEnds
        })
        .unwrap();
    viewer.continuous(true).unwrap();
    viewer.watch(Duration::from_millis(100)).unwrap();
    assert!(viewer.key_codes);
    assert_eq!(
        viewer.screens,
        [(1, 0, 0, 300, 200), (2, 300, 40, 200, 230)]
    );
    let mut shown = Vec::new();
    let before = viewer.updates;
    for round in 0..30 {
        shown = picture(200, 230, round);
        show(&placed[1], &shown);
        server.screen.ring();
        viewer.watch(Duration::from_millis(10)).unwrap();
    }
    assert!(viewer.updates - before >= 15, "{}", viewer.updates - before);
    settled(&mut viewer);
    assert_eq!(worst(&viewer, (300, 40), (200, 230), &shown), 0);

    // A window moved by (30, 20) is moved by the viewer itself.
    let row = 200 * 4;
    let mut moved = shown.clone();
    for y in 0..100 {
        let from = (y + 10) * row + 10 * 4;
        let to = (y + 30) * row + 40 * 4;
        moved[to..to + 400].copy_from_slice(&shown[from..from + 400]);
    }
    let to = Rect::new(40, 30, 100, 100);
    let step = Move {
        from_x: 10,
        from_y: 10,
        to,
    };
    placed[1].surface.show(&moved, row, &[step], &[to]);
    server.screen.ring();
    let mut copied = false;
    while let Some(event) = viewer.next(Duration::from_millis(900)).unwrap() {
        copied |= matches!(event, Event::Update(kinds) if kinds.contains(&COPY));
    }
    assert!(copied);
    assert_eq!(worst(&viewer, (300, 40), (200, 230), &moved), 0);

    // The pointer: how it looks, and where another put it.
    server.screen.pointer_looks(Shape {
        width: 2,
        height: 1,
        hot_x: 1,
        hot_y: 0,
        pixels: vec![255, 0, 0, 255, 0, 0, 0, 0],
    });
    server.screen.pointer_at(333, 44, true);
    settled(&mut viewer);
    assert_eq!(
        viewer.cursor,
        Some((2, 1, 1, 0, vec![255, 0, 0, 255, 0, 0, 0, 0]))
    );
    assert_eq!(viewer.pointer, Some((333, 44)));

    // A display is taken away.
    server.screen.set_displays(placed[..1].to_vec());
    settled(&mut viewer);
    assert_eq!((viewer.width, viewer.height), (300, 200));
    assert_eq!(viewer.screens.len(), 1);
}

#[test]
fn a_simple_viewer_sees_the_pointer_in_the_picture() {
    let server = server(View::All);
    let placed = server.screen.layout().displays;
    let ground = vec![0x80u8; 300 * 200 * 4];
    show(&placed[0], &ground);
    server.screen.pointer_looks(Shape {
        width: 1,
        height: 1,
        hot_x: 0,
        hot_y: 0,
        pixels: vec![255, 0, 0, 255],
    });
    server.screen.pointer_at(10, 20, true);
    let mut viewer = Viewer::connect(&server.address, PASSWORD, SignIn::Old).unwrap();
    viewer.can(&[TIGHT]).unwrap();
    viewer.ask(false).unwrap();
    let at = |viewer: &Viewer, x: usize, y: usize| viewer.pixels[y * viewer.width + x];
    viewer
        .until("the pointer", |viewer, _| at(viewer, 10, 20) == 0x00ff_0000)
        .unwrap();
    server.screen.pointer_at(110, 120, true);
    viewer.ask(true).unwrap();
    viewer
        .until("the pointer elsewhere", |viewer, _| {
            at(viewer, 110, 120) == 0x00ff_0000 && at(viewer, 10, 20) == 0x0080_8080
        })
        .unwrap();
}

fn wait_for(server: &Server, wanted: &[&str]) {
    let began = Instant::now();
    loop {
        let heard = server.heard.lock().unwrap().clone();
        if heard == wanted {
            return;
        }
        assert!(began.elapsed() < Duration::from_secs(10), "{heard:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn keys_the_pointer_and_the_clipboard_go_to_the_machine() {
    let server = server(View::Display(1));
    let mut viewer = Viewer::connect(&server.address, PASSWORD, SignIn::Encrypted).unwrap();
    assert_eq!((viewer.width, viewer.height), (200, 230));
    assert!(viewer.name.ends_with(": TWO"), "{}", viewer.name);
    viewer.can(&ALL).unwrap();
    viewer.key(0x61, true).unwrap();
    viewer.key(0x61, false).unwrap();
    viewer.key_code(0xff52, 0xc8, true).unwrap();
    // On the second display, which begins at (300, 40).
    viewer.point(5, 6, 0b1).unwrap();
    viewer.point(5, 6, 0b1000).unwrap();
    viewer.copy("old").unwrap();
    // The clipboard that knows every letter: it has one, is asked, gives.
    viewer.clipboard(&gevrek_remote::clipboard::has()).unwrap();
    let mut expected = vec![
        "key 0x61 None true",
        "key 0x61 None false",
        "key 0xff52 Some(200) true",
        "point 305 46",
        "button 0 true",
        "point 305 46",
        "button 0 false",
        "button 3 true",
        "copy old",
    ];
    wait_for(&server, &expected);
    viewer
        .until("the question for the text", |_, event| {
            *event == Event::Clipboard(gevrek_remote::clipboard::ask())
        })
        .unwrap();
    viewer
        .clipboard(&gevrek_remote::clipboard::text("ığüşöç €"))
        .unwrap();
    expected.push("copy ığüşöç €");
    wait_for(&server, &expected);

    // The other way.
    server.screen.copied(0, "from here");
    viewer
        .until("the word that there is a text", |_, event| {
            *event == Event::Clipboard(gevrek_remote::clipboard::has())
        })
        .unwrap();
    viewer.clipboard(&gevrek_remote::clipboard::ask()).unwrap();
    viewer
        .until("the text", |_, event| {
            *event == Event::Clipboard(gevrek_remote::clipboard::text("from here"))
        })
        .unwrap();

    // Only looking: nothing arrives.
    server.manners.lock().unwrap().view_only = true;
    viewer.key(0x62, true).unwrap();
    viewer.point(1, 1, 1).unwrap();
    viewer.copy("no").unwrap();
    drop(viewer);
    expected.push("gone");
    wait_for(&server, &expected);
    let began = Instant::now();
    while server.screen.is_watched() {
        assert!(began.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(5));
    }
}
