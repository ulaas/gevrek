//! The client and the server's own sessions, on a line within this machine.

#![cfg(any(windows, target_os = "linux"))]

use gevrek_remote::screen::{Layout, Placed, Screen, Surface};
use gevrek_remote::security::{let_in, Identity, Rules};
use gevrek_remote::session::{serve, Manners, View};
use gevrek_remote::{line, Input, Key};
use gevrek_remote_window::machines::Machine;
use gevrek_remote_window::picture::Picture;
use gevrek_remote_window::viewer::{run, Clipboard, News, Out};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

const PASSWORD: &str = "a good password";
type Heard = Arc<Mutex<Vec<String>>>;

struct Hands(Heard);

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
    fn copy(&mut self, _: &str) {}
    fn let_go(&mut self) {}
    fn resize(&mut self, width: i32, height: i32) -> bool {
        self.note(format!("size {width} {height}"));
        true
    }
}
impl Hands {
    fn note(&self, what: String) {
        self.0.lock().unwrap().push(what);
    }
}

/// A machine with one window, which can lose the line and the window.
struct There {
    screen: Arc<Screen>,
    heard: Heard,
    machine: Machine,
    line: Arc<Mutex<Option<TcpStream>>>,
    gone: Arc<AtomicBool>,
    /// Why nobody is let in now.
    refuses: Arc<Mutex<Option<String>>>,
}

/// A picture with something for each way of Tight: one colour, two, many,
/// and a kind of photograph.
fn pixels(width: i32, height: i32, seed: u32) -> Vec<u8> {
    let mut noise = seed | 1;
    (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .flat_map(|(x, y)| {
            noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let colour = match (x / 128 + y / 128) % 4 {
                0 => 0x20_4060 + seed,
                1 => [0, 0xff_ffff][(x / 3 + y / 5) as usize % 2],
                2 => 0x01_0203 * ((x + y) as u32 % 12),
                _ => ((x as u32 & 0xff) << 16) | ((y as u32 & 0xff) << 8) | noise >> 29,
            };
            colour.to_le_bytes()
        })
        .collect()
}

impl There {
    fn new(width: i32, height: i32) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let (certificate, key) = Identity::make().unwrap();
        let identity = Arc::new(Identity::of(certificate, key).unwrap());
        let there = Self {
            screen: Arc::default(),
            heard: Heard::default(),
            machine: Machine {
                address: listener.local_addr().unwrap().to_string(),
                fingerprint: identity.fingerprint.clone(),
                password: PASSWORD.to_string(),
            },
            line: Arc::default(),
            gone: Arc::default(),
            refuses: Arc::default(),
        };
        there.show(width, height, 1);
        let (screen, heard) = (Arc::clone(&there.screen), Arc::clone(&there.heard));
        let (kept, gone) = (Arc::clone(&there.line), Arc::clone(&there.gone));
        let refuses = Arc::clone(&there.refuses);
        std::thread::spawn(move || {
            for socket in listener.incoming() {
                let socket = socket.unwrap();
                *kept.lock().unwrap() = Some(socket.try_clone().unwrap());
                let (mut reader, mut writer) = line::halves(socket).unwrap();
                let rules = Rules {
                    identity: &identity,
                    password: PASSWORD,
                    allow_unencrypted: false,
                    client: &|_| None,
                    pair: &|_| None,
                    admit: &|_, _| refuses.lock().unwrap().clone().map_or(Ok(()), Err),
                };
                let Ok(came) = let_in(&mut reader, &mut writer, &rules) else {
                    heard.lock().unwrap().push("not let in".to_string());
                    continue;
                };
                heard.lock().unwrap().push(came.name);
                if gone.load(Ordering::SeqCst) {
                    gevrek_remote::windows::tell_gone(reader, writer).unwrap();
                    continue;
                }
                let manners = Manners {
                    view_only: false,
                    clipboard: false,
                    max_fps: 240,
                };
                let _ = serve(
                    reader,
                    writer,
                    Arc::clone(&screen),
                    View::Window,
                    Arc::new(Mutex::new(manners)),
                    Box::new(Hands(Arc::clone(&heard))),
                );
            }
        });
        there
    }

    fn show(&self, width: i32, height: i32, seed: u32) {
        let surface = Arc::new(Surface::new("A window", width, height));
        self.screen.set_displays(vec![Placed {
            x: 0,
            y: 0,
            surface: Arc::clone(&surface),
        }]);
        let whole = [surface.whole()];
        let bytes = pixels(width, height, seed);
        surface.show(&bytes, width as usize * 4, &[], &whole);
        self.screen.ring();
    }

    fn cut(&self) {
        if let Some(line) = self.line.lock().unwrap().take() {
            let _ = line.shutdown(std::net::Shutdown::Both);
        }
    }

    fn heard(&self, what: &str) {
        until(what, || {
            self.heard.lock().unwrap().iter().any(|heard| heard == what)
        });
    }
}

fn until(what: &str, mut so: impl FnMut() -> bool) {
    let began = Instant::now();
    while !so() {
        assert!(began.elapsed() < Duration::from_secs(15), "never: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

struct Here {
    picture: Arc<Mutex<Picture>>,
    news: mpsc::Receiver<News>,
}

impl Here {
    fn new(machine: &Machine) -> Self {
        let picture = Arc::new(Mutex::new(Picture::default()));
        let (tell, news) = mpsc::channel();
        let (shown, machine) = (Arc::clone(&picture), machine.clone());
        std::thread::spawn(move || {
            let clipboard = Clipboard::start(|_| {}).unwrap();
            run(&machine, 42, &shown, &clipboard, move |news| {
                let _ = tell.send(news);
            });
        });
        Self { picture, news }
    }

    fn next<T>(&self, is: impl Fn(News) -> Option<T>) -> T {
        loop {
            let news = self.news.recv_timeout(Duration::from_secs(15)).unwrap();
            if let Some(found) = is(news) {
                return found;
            }
        }
    }

    fn connected(&self) -> Out {
        self.next(|news| match news {
            News::Connected(out) => Some(out),
            _ => None,
        })
    }

    /// (What was sent roughly is sent again without loss when it rests.)
    fn shows(&self, width: i32, height: i32, seed: u32) {
        let wanted: Vec<u32> = pixels(width, height, seed)
            .as_chunks::<4>()
            .0
            .iter()
            .map(|four| u32::from_le_bytes(*four))
            .collect();
        until("the same picture", || {
            let picture = self.picture.lock().unwrap();
            (picture.width, picture.height) == (width as usize, height as usize)
                && picture.pixels == wanted
        });
    }
}

#[test]
fn a_window_is_shown_as_it_is_and_hears_what_is_done_here() {
    let there = There::new(700, 500);
    let here = Here::new(&there.machine);
    let out = here.connected();
    there.heard("gevrek-window:42");
    here.shows(700, 500, 1);
    there.show(700, 500, 2);
    here.shows(700, 500, 2);

    out.resize(900, 640);
    there.heard("size 900 640");
    there.show(900, 640, 3);
    here.shows(900, 640, 3);

    out.key(0x61, 0x1e, true);
    there.heard("key 0x61 Some(30) true");
    out.key(0x20ac, 0, true);
    there.heard("key 0x20ac None true");
    out.point(12, 34, 1);
    there.heard("point 12 34");
    there.heard("button 0 true");
    // (The server tells first that it takes the ones beyond seven.)
    out.point(12, 34, 1 << 8);
    there.heard("button 8 true");
    there.heard("button 0 false");
}

#[test]
fn a_line_that_goes_comes_back_and_a_window_that_goes_ends_it() {
    let there = There::new(300, 200);
    let here = Here::new(&there.machine);
    here.connected();
    here.shows(300, 200, 1);
    there.cut();
    here.next(|news| matches!(news, News::Lost).then_some(()));
    there.show(320, 200, 2);
    here.connected();
    here.shows(320, 200, 2);

    there.gone.store(true, Ordering::SeqCst);
    there.cut();
    let why = here.next(|news| match news {
        News::Over(why) => Some(why),
        _ => None,
    });
    assert_eq!(why, None);
}

/// While the whole desktop is shown there it is tried again; a password that is
/// no longer right is not (it would be made to wait for longer each time).
#[test]
fn a_window_waits_for_the_desktop_and_not_for_a_wrong_password() {
    let there = There::new(100, 100);
    let refuse = |why: Option<&str>| {
        *there.refuses.lock().unwrap() = why.map(str::to_string);
        there.heard.lock().unwrap().clear();
        there.cut();
    };
    let here = Here::new(&there.machine);
    here.connected();
    refuse(Some(gevrek_model::remote::DESKTOP_IS_SHOWN));
    there.heard("not let in");
    refuse(None);
    here.connected();
    refuse(Some("The password is wrong"));
    let why = here.next(|news| match news {
        News::Over(why) => Some(why.expect("a reason")),
        _ => None,
    });
    assert!(why.contains("password is wrong"), "{why}");
}

#[test]
fn a_machine_that_is_another_one_is_not_told_the_password() {
    let there = There::new(100, 100);
    let mut machine = there.machine.clone();
    machine.fingerprint = "00:11".to_string();
    let over = |news| match news {
        News::Over(why) => Some(why.expect("a reason")),
        _ => None,
    };
    let why = Here::new(&machine).next(over);
    assert!(why.contains("another certificate"), "{why}");
    there.heard("not let in");

    let mut machine = there.machine.clone();
    machine.password = "another password".to_string();
    let why = Here::new(&machine).next(over);
    assert!(why.contains("does not let"), "{why}");
}

/// Each side shows that it knows the code. One that only says it does, or
/// lets everybody in, is not taken for the machine that is meant.
#[test]
fn a_machine_is_paired_by_a_code_that_both_know() {
    use gevrek_model::remote::{RemoteTell, CODE_IS_WRONG};
    use gevrek_remote::{pairing, windows};
    use gevrek_remote_window::control::Control;
    use gevrek_remote_window::line::reach;
    const CODE: &str = "K7QF-2MXD";

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let there = std::thread::spawn(move || {
        let (certificate, key) = Identity::make().unwrap();
        let identity = Identity::of(certificate, key).unwrap();
        for honest in [true, true, false] {
            let (mut reader, mut writer) = line::halves(listener.accept().unwrap().0).unwrap();
            let rules = Rules {
                identity: &identity,
                password: PASSWORD,
                allow_unencrypted: false,
                client: &|_| None,
                pair: &|given| {
                    if honest {
                        pairing::answer(given, CODE, &identity.fingerprint)
                    } else {
                        Some("00".repeat(32))
                    }
                },
                admit: &|_, _| Ok(()),
            };
            let Ok(came) = let_in(&mut reader, &mut writer, &rules) else {
                continue;
            };
            let proof = came.paired.expect("it came by the code");
            windows::tell(&mut writer, &RemoteTell::Paired { proof }).unwrap();
            let windows = Vec::new();
            let _ = windows::tell(&mut writer, &RemoteTell::Windows { windows });
            // (Until it goes.)
            let _ = reader.skip(1);
        }
    });
    let pair = |code| Control::pair(reach(&address).unwrap(), code).map(drop);
    pair("k7qf2mxd").unwrap();
    let why = pair("K7QF-2MXE").unwrap_err();
    assert!(why.to_string().ends_with(CODE_IS_WRONG), "{why:#}");
    let why = pair(CODE).unwrap_err();
    assert!(why.to_string().contains("another machine"), "{why:#}");
    there.join().unwrap();
}
