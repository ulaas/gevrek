//! The ports, who is at them, and what the window manager is told.

use crate::screen::{locked, Screen};
use crate::security::{self, Came, Guard, Identity, Rules, WrongPassword};
use crate::session::{self, machine_name, Manners, View};
use crate::{line, system, windows};
use anyhow::{Context, Result};
use gevrek_model::remote::{
    RemoteConfig, RemoteReach, RemoteState, RemoteStatus, RemoteViewer, MOST_DISPLAYS,
};
use gevrek_system::remote_secret;
use std::collections::BTreeMap;
use std::io::{BufRead, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

/// So many may be at the door at once, not let in yet.
const MOST_AT_THE_DOOR: usize = 8;
/// A person types a password in this time. (Not a time to read in: whoever
/// sends a letter now and then would stay at the door for ever.)
const SIGN_IN: Duration = Duration::from_secs(120);
/// How often the password and the displays are looked at.
const LOOK: Duration = Duration::from_secs(1);

/// What the threads of the connections share.
struct Desk {
    screen: Arc<Screen>,
    manners: Arc<Mutex<Manners>>,
    config: Mutex<RemoteConfig>,
    identity: Identity,
    guard: Guard,
    at_the_door: AtomicUsize,
    next: AtomicU64,
    connections: Mutex<BTreeMap<u64, Connection>>,
    changed: mpsc::Sender<Event>,
}

struct Connection {
    /// To end it.
    socket: TcpStream,
    since: Instant,
    /// What is told of it, once it was let in.
    viewer: Option<RemoteViewer>,
}

enum Event {
    Config(Box<RemoteConfig>),
    /// The window manager is gone.
    End,
    Viewers,
}

/// The ports that are open.
struct Doors {
    ports: Vec<u16>,
    stop: Arc<AtomicBool>,
    local: Vec<SocketAddr>,
}

impl Drop for Doors {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // (A thread that waits at a port wakes for whoever comes.)
        for address in &self.local {
            let _ = TcpStream::connect_timeout(address, Duration::from_millis(200));
        }
    }
}

/// Somebody who is not let in yet, counted for as long.
struct Door(Arc<Desk>);

impl Door {
    fn at(desk: &Arc<Desk>) -> Self {
        desk.at_the_door.fetch_add(1, Ordering::SeqCst);
        Self(Arc::clone(desk))
    }
}

impl Drop for Door {
    fn drop(&mut self) {
        self.0.at_the_door.fetch_sub(1, Ordering::SeqCst);
    }
}

/// What decides which ports are open.
#[derive(Clone, PartialEq)]
struct Wanted {
    port: u16,
    reach: RemoteReach,
    displays: Vec<String>,
}

/// Serve until the program's input ends. Settings come on it, a line each;
/// `tell` gets how it is, a line each time that changes.
pub fn run(mut tell: impl Write) -> Result<()> {
    let (events, heard) = mpsc::channel();
    let desk = Arc::new(Desk {
        screen: Arc::default(),
        manners: Arc::default(),
        config: Mutex::default(),
        identity: Identity::load().context("no certificate can be made")?,
        guard: Guard::default(),
        at_the_door: AtomicUsize::new(0),
        next: AtomicU64::new(1),
        connections: Mutex::default(),
        changed: events.clone(),
    });
    system::start(Arc::clone(&desk.screen), Arc::clone(&desk.manners))?;
    read_settings(events)?;

    let mut doors: Option<(Wanted, Result<Doors, String>)> = None;
    let mut password_set: Option<SystemTime> = remote_secret::password_set_at();
    let mut said = None;
    let mut configured = false;
    let mut displays = Vec::new();
    let mut displays_looked: Option<Instant> = None;
    loop {
        match heard.recv_timeout(LOOK) {
            Ok(Event::Config(config)) => {
                *locked(&desk.manners) = Manners {
                    view_only: config.view_only,
                    clipboard: config.clipboard,
                    max_fps: config.max_fps,
                };
                let windows = config.windows;
                let before = std::mem::replace(&mut *locked(&desk.config), *config);
                let now = locked(&desk.config).clone();
                // Who came in by what is no longer allowed goes.
                if configured
                    && (before.reach != now.reach
                        || before.windows && !windows
                        || before.allow_unencrypted && !now.allow_unencrypted)
                {
                    desk.end_all();
                }
                configured = true;
                displays_looked = None;
            }
            Ok(Event::End) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Ok(Event::Viewers) | Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if !configured {
            continue;
        }
        desk.end(|connection| connection.viewer.is_none() && connection.since.elapsed() > SIGN_IN);
        let set = remote_secret::password_set_at();
        if set != password_set {
            // Another password: whoever came in by the old one goes.
            password_set = set;
            desk.end_all();
        }
        let config = locked(&desk.config).clone();
        if !config.display_ports {
            displays.clear();
        } else if displays_looked.is_none_or(|looked| looked.elapsed() > 3 * LOOK) {
            displays = system::display_names();
            displays.truncate(usize::from(MOST_DISPLAYS));
            displays_looked = Some(Instant::now());
        }
        let mut status = RemoteStatus {
            port: config.port,
            fingerprint: desk.identity.fingerprint.clone(),
            ..RemoteStatus::default()
        };
        if set.is_none() {
            doors = None;
            status.state = RemoteState::NeedsPassword;
        } else {
            let wanted = Wanted {
                port: config.port,
                reach: config.reach,
                displays: displays.clone(),
            };
            let retry = matches!(&doors, Some((_, Err(_))));
            if retry || doors.as_ref().is_none_or(|(known, _)| *known != wanted) {
                // (The old ones first: the new may be on the same port.)
                drop(doors.take());
                let opened = desk.open(&wanted).map_err(|error| format!("{error:#}"));
                doors = Some((wanted.clone(), opened));
            }
            match &doors {
                Some((_, Ok(doors))) => {
                    status.state = RemoteState::Listening;
                    status.addresses = addresses(config.reach);
                    status.display_ports = wanted
                        .displays
                        .iter()
                        .cloned()
                        .zip(doors.ports.iter().skip(1).copied())
                        .collect();
                }
                Some((_, Err(error))) => {
                    status.state = RemoteState::Failed;
                    status.error = error.clone();
                }
                None => {}
            }
        }
        status.viewers = locked(&desk.connections)
            .values()
            .filter_map(|connection| connection.viewer.clone())
            .collect();
        if said.as_ref() != Some(&status) {
            log::info!(
                "the remote desktop is {} ({} viewers){}{}",
                status.state.name(),
                status.viewers.len(),
                if status.error.is_empty() { "" } else { ": " },
                status.error
            );
            writeln!(tell, "{}", serde_json::to_string(&status)?)?;
            tell.flush()?;
            said = Some(status);
        }
    }
    drop(doors);
    // Every viewer's thread lets go of the keys it holds as it ends.
    desk.end_all();
    let began = Instant::now();
    while !locked(&desk.connections).is_empty() && began.elapsed() < Duration::from_secs(2) {
        std::thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}

/// This machine as a viewer is told it.
fn addresses(reach: RemoteReach) -> Vec<String> {
    if reach == RemoteReach::ThisMachine {
        return vec!["localhost".to_string()];
    }
    let mut addresses = Vec::new();
    // (Nothing is sent: the system is only asked which way it would go.
    // The address is one kept for documentation.)
    let way = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).and_then(|socket| {
        socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9))?;
        socket.local_addr()
    });
    if let Ok(own) = way {
        if !own.ip().is_unspecified() && !own.ip().is_loopback() {
            addresses.push(own.ip().to_string());
        }
    }
    addresses.push(machine_name());
    addresses
}

fn bind(reach: RemoteReach, port: u16) -> Result<Vec<TcpListener>> {
    let (v4, v6) = if reach == RemoteReach::ThisMachine {
        (Ipv4Addr::LOCALHOST, Ipv6Addr::LOCALHOST)
    } else {
        (Ipv4Addr::UNSPECIFIED, Ipv6Addr::UNSPECIFIED)
    };
    let taken = || format!("port {port} cannot be listened on");
    // (On Linux the one for every IPv6 address is for IPv4 too.)
    if cfg!(target_os = "linux") && reach != RemoteReach::ThisMachine {
        if let Ok(both) = TcpListener::bind((v6, port)) {
            return Ok(vec![both]);
        }
        return Ok(vec![TcpListener::bind((v4, port)).with_context(taken)?]);
    }
    let mut listeners = vec![TcpListener::bind((v4, port)).with_context(taken)?];
    // (A machine may have no IPv6.)
    listeners.extend(TcpListener::bind((v6, port)));
    Ok(listeners)
}

impl Desk {
    fn open(self: &Arc<Self>, wanted: &Wanted) -> Result<Doors> {
        let mut doors = Doors {
            ports: Vec::new(),
            stop: Arc::default(),
            local: Vec::new(),
        };
        let views = std::iter::once(View::All).chain((0..wanted.displays.len()).map(View::Display));
        for (port, view) in (wanted.port..).zip(views) {
            for listener in bind(wanted.reach, port)? {
                let own = listener.local_addr()?;
                doors.local.push(SocketAddr::new(
                    if own.is_ipv4() {
                        IpAddr::V4(Ipv4Addr::LOCALHOST)
                    } else {
                        IpAddr::V6(Ipv6Addr::LOCALHOST)
                    },
                    port,
                ));
                let (desk, view, stop) = (Arc::clone(self), view.clone(), Arc::clone(&doors.stop));
                std::thread::Builder::new()
                    .name("gevrek-remote-door".to_string())
                    .spawn(move || {
                        for socket in listener.incoming() {
                            if stop.load(Ordering::SeqCst) {
                                break;
                            }
                            match socket {
                                Ok(socket) => desk.knocks(socket, view.clone()),
                                // (Not again and again at once.)
                                Err(_) => std::thread::sleep(Duration::from_millis(100)),
                            }
                        }
                    })?;
            }
            doors.ports.push(port);
        }
        Ok(doors)
    }

    fn end_all(&self) {
        self.end(|_| true);
    }

    fn end(&self, which: impl Fn(&Connection) -> bool) {
        for connection in locked(&self.connections).values().filter(|one| which(one)) {
            let _ = connection.socket.shutdown(std::net::Shutdown::Both);
        }
    }

    /// Somebody connects.
    fn knocks(self: &Arc<Self>, socket: TcpStream, view: View) {
        let (Ok(peer), Ok(own)) = (socket.peer_addr(), socket.local_addr()) else {
            return;
        };
        let peer = peer.ip().to_canonical();
        let reach = locked(&self.config).reach;
        if !security::may_knock(reach, peer, own.ip()) {
            log::warn!("{peer} is not let to the remote desktop: it is not in reach");
            return;
        }
        if let Some(wait) = self.guard.waits(peer) {
            log::warn!(
                "{peer} guessed the password wrong too often and waits {} s",
                wait.as_secs()
            );
            return;
        }
        if self.at_the_door.load(Ordering::SeqCst) >= MOST_AT_THE_DOOR {
            log::warn!("{peer} is not let to the remote desktop: too many are at the door");
            return;
        }
        let Ok(to_end) = socket.try_clone() else {
            return;
        };
        let door = Door::at(self);
        let number = self.next.fetch_add(1, Ordering::SeqCst);
        locked(&self.connections).insert(
            number,
            Connection {
                socket: to_end,
                since: Instant::now(),
                viewer: None,
            },
        );
        let desk = Arc::clone(self);
        let started = std::thread::Builder::new()
            .name("gevrek-remote-viewer".to_string())
            .spawn(move || {
                /// Taken off the list also when the thread falls over.
                struct Gone(Arc<Desk>, u64);
                impl Drop for Gone {
                    fn drop(&mut self) {
                        locked(&self.0.connections).remove(&self.1);
                        let _ = self.0.changed.send(Event::Viewers);
                    }
                }
                let gone = Gone(desk, number);
                match gone.0.receive(socket, peer, number, view, door) {
                    Ok(()) => log::info!("{peer} left the remote desktop"),
                    Err(error) => log::info!("{peer} and the remote desktop: {error:#}"),
                }
            });
        if started.is_err() {
            locked(&self.connections).remove(&number);
        }
    }

    fn receive(
        &self,
        socket: TcpStream,
        peer: IpAddr,
        number: u64,
        view: View,
        door: Door,
    ) -> Result<()> {
        socket.set_nodelay(true)?;
        // (A viewer that no longer takes anything is gone.)
        socket.set_write_timeout(Some(Duration::from_secs(30)))?;
        let (mut reader, mut writer) = line::halves(socket)?;
        let allow_unencrypted = locked(&self.config).allow_unencrypted;
        let came_in = remote_secret::password()
            .context("there is no password")
            .and_then(|password| {
                let rules = Rules {
                    identity: &self.identity,
                    allow_unencrypted,
                    password: &password,
                };
                security::let_in(&mut reader, &mut writer, &rules)
            });
        drop(door);
        let Came { encrypted, name } = match came_in {
            Ok(came) => came,
            Err(error) => {
                if error.is::<WrongPassword>() {
                    self.guard.was_wrong(peer);
                }
                return Err(error);
            }
        };
        self.guard.was_right(peer);
        let asked = windows::asked(&name);
        if asked.is_some() && !locked(&self.config).windows {
            if asked == Some(windows::Asked::List) {
                windows::refuse(&mut writer, "Its windows are not shared: gevrek studio there, page Remote desktop, has the switch")?;
            }
            anyhow::bail!("it asks for windows, which are not shared");
        }
        let shows = match &view {
            _ if asked == Some(windows::Asked::List) => "the list of windows".to_string(),
            _ if asked.is_some() => "one window".to_string(),
            View::Window => "one window".to_string(),
            View::All => "all displays".to_string(),
            View::Display(place) => format!("display {}", place + 1),
        };
        log::info!(
            "{peer} came to the remote desktop and sees {shows} ({})",
            if encrypted {
                "encrypted"
            } else {
                "NOT encrypted"
            }
        );
        if let Some(connection) = locked(&self.connections).get_mut(&number) {
            connection.viewer = Some(RemoteViewer {
                address: peer.to_string(),
                shows,
                encrypted,
            });
        }
        let _ = self.changed.send(Event::Viewers);
        match asked {
            Some(windows::Asked::List) => {
                return windows::tell_of_all(reader, writer, &self.manners);
            }
            Some(windows::Asked::One(window)) => {
                return windows::show_one(reader, writer, window, &self.manners);
            }
            None => {}
        }
        let input = system::input(Arc::clone(&self.screen))?;
        session::serve(
            reader,
            writer,
            Arc::clone(&self.screen),
            view,
            Arc::clone(&self.manners),
            input,
        )
    }
}

/// Hear the window manager, on a thread of its own.
fn read_settings(events: mpsc::Sender<Event>) -> Result<()> {
    std::thread::Builder::new()
        .name("gevrek-remote-told".to_string())
        .spawn(move || {
            for line in std::io::stdin().lock().lines() {
                let Ok(line) = line else { break };
                match serde_json::from_str::<RemoteConfig>(&line) {
                    Ok(config) => {
                        let _ = events.send(Event::Config(Box::new(config)));
                    }
                    Err(error) => log::warn!("settings that are not understood: {error}"),
                }
            }
            let _ = events.send(Event::End);
        })?;
    Ok(())
}
