//! gevrek-remote-window: windows of another machine that runs gevrek, as
//! windows of this one. `gevrek remote …` is this program.

#[cfg(not(any(windows, target_os = "linux")))]
fn main() {
    eprintln!("Remote windows are shown on Windows and Linux; not on macOS yet.");
    std::process::exit(1);
}

#[cfg(any(windows, target_os = "linux"))]
fn main() -> anyhow::Result<()> {
    program::main()
}

#[cfg(any(windows, target_os = "linux"))]
mod program {
    use anyhow::{bail, Context, Result};
    use clap::{Parser, Subcommand};
    use gevrek_model::remote::{RemoteProgram, RemoteTell, RemoteWindow, CLIENT_IS_GONE};
    use gevrek_remote_window::control::Control;
    use gevrek_remote_window::machines::{self, Machine};
    use gevrek_remote_window::{carry, line, window};
    use gevrek_system::{remote_pairing, remote_windows};
    use std::io::{IsTerminal, Write};
    use std::path::PathBuf;
    use std::process::{Command, Stdio};
    use std::time::Duration;

    /// Windows and programs of another machine that runs gevrek
    #[derive(Parser)]
    #[command(name = "gevrek remote", version)]
    struct Cli {
        #[command(subcommand)]
        what: What,
    }

    #[derive(Subcommand)]
    enum What {
        /// Get to know a machine: its remote desktop is on, and shows windows
        Add {
            /// What it is called here: small letters, digits, hyphens
            name: String,
            /// Its name or number in the network, with `:port` where it is not
            /// the usual one
            address: String,
            /// The fingerprint gevrek studio shows there. Without it you are
            /// asked whether the one that is seen is right
            #[arg(long)]
            fingerprint: Option<String>,
            /// By a pairing code, which is asked for: neither the password
            /// nor the fingerprint is needed then
            #[arg(long, conflicts_with = "fingerprint")]
            code: bool,
        },
        /// Make up a code by which another machine can add this one: of use
        /// once, for five minutes
        Pair,
        /// The fingerprint of the certificate a machine shows
        Fingerprint { address: String },
        /// Whether a known machine answers and lets this one in
        Try { name: String },
        /// Call a machine something else here
        Rename { name: String, new: String },
        /// A known machine is found at another address now
        Address { name: String, address: String },
        /// The machines that are known
        Machines,
        /// Forget a machine, and have it forget this one
        Forget { name: String },
        /// The windows that are open there
        Windows {
            name: String,
            #[arg(long)]
            json: bool,
        },
        /// Show a window of it here. (Closing it here only hides it.)
        Open {
            name: String,
            /// Its number, or a part of its title that no other has
            window: String,
        },
        /// Hide a window of it here; it stays open there
        Hide { name: String, window: String },
        /// Close a window there
        Close { name: String, window: String },
        /// The programs that can be started there
        Programs {
            name: String,
            #[arg(long)]
            json: bool,
        },
        /// Start a program there and show its window here
        Start {
            name: String,
            /// Its id, or its name
            program: String,
        },
        /// Send files and folders there, into its folder for downloads. (Files
        /// that are dropped on a window of it go there as well)
        Send {
            name: String,
            #[arg(required = true)]
            files: Vec<PathBuf>,
        },
        /// Fetch a file or a folder from there
        Get {
            name: String,
            /// From the root on, or from `~`, the home there
            path: String,
            /// In place of the folder for downloads
            #[arg(long)]
            into: Option<PathBuf>,
        },
        /// Tell of its windows, a line of JSON whenever that changes, for as
        /// long as somebody holds this program's input
        #[command(hide = true)]
        Watch { name: String },
        #[command(hide = true)]
        Show { name: String, window: u64 },
    }

    pub fn main() -> Result<()> {
        match Cli::parse().what {
            What::Add {
                name,
                address,
                fingerprint: _,
                code: true,
            } => pair(&name, address),
            What::Add {
                name,
                address,
                fingerprint,
                code: false,
            } => add(&name, address, fingerprint),
            What::Pair => {
                let code = remote_pairing::make().context("no code can be made up")?;
                println!(
                    "{code}\n\nOf use once, for five minutes. On the other machine:\n\n  \
                     gevrek remote add <name> <this machine's address> --code\n\nThe remote \
                     desktop has to be on here, and \"Windows\" with it."
                );
                Ok(())
            }
            What::Send { name, files } => {
                let whole = files.iter().map(|path| carry::size(path)).sum();
                let places = carry::send(&name, &files, &mut progress(whole))?;
                for place in places {
                    println!("{place}");
                }
                Ok(())
            }
            What::Get { name, path, into } => {
                for place in carry::get(&name, &path, into, &mut |_| {})? {
                    println!("{}", place.display());
                }
                Ok(())
            }
            What::Machines => {
                let names = machines::names();
                if names.is_empty() {
                    println!("No machine is known: gevrek remote add <name> <address>");
                }
                for name in names {
                    match machines::get(&name) {
                        Ok(machine) => println!("{name}\t{}", machine.address),
                        Err(error) => println!("{name}\t{error:#}"),
                    }
                }
                Ok(())
            }
            What::Fingerprint { address } => {
                println!("{}", line::reach(&address)?.fingerprint);
                Ok(())
            }
            What::Try { name } => {
                let windows = Control::to(&name)?.windows.len();
                println!("{name} answers: {windows} windows are open there");
                Ok(())
            }
            What::Rename { name, new } => {
                machines::rename(&name, &new)?;
                println!("{name} is called {new} now");
                Ok(())
            }
            What::Address { name, address } => {
                let machine = Machine {
                    address,
                    ..machines::get(&name)?
                };
                // (Refused where another certificate is shown there.)
                Control::new(&machine)?;
                machines::keep(&name, &machine)?;
                println!("{name} is at {} now", machine.address);
                Ok(())
            }
            What::Forget { name } => forget(&name),
            What::Windows { name, json } => {
                let control = Control::to(&name)?;
                if json {
                    println!("{}", serde_json::to_string_pretty(&control.windows)?);
                } else {
                    for window in &control.windows {
                        println!("{}\t{}\t{}", window.window, window.app, window.title);
                    }
                }
                Ok(())
            }
            What::Open { name, window } => {
                let control = Control::to(&name)?;
                open(&name, control.find(&window)?)
            }
            What::Hide { name, window } => {
                // (By its number without asking there: that machine may be
                // out of reach.)
                let window = match window.parse() {
                    Ok(number) => number,
                    Err(_) => {
                        let control = Control::to(&name)?;
                        control.find(&window)?.window
                    }
                };
                if !remote_windows::hide(&name, window) {
                    bail!("That window is not shown here");
                }
                Ok(())
            }
            What::Watch { name } => watch(&name),
            What::Close { name, window } => {
                let mut control = Control::to(&name)?;
                let window = control.find(&window)?.clone();
                control.close(window.window).with_context(|| {
                    format!(
                        "{} is still open (it may be asking something)",
                        window.title
                    )
                })?;
                println!("{} is closed", window.title);
                Ok(())
            }
            What::Programs { name, json } => {
                let programs = programs(&name, &mut Control::to(&name)?)?;
                if json {
                    println!("{}", serde_json::to_string_pretty(&programs)?);
                } else {
                    for program in programs {
                        println!("{}\t{}", program.name, program.id);
                    }
                }
                Ok(())
            }
            What::Start { name, program } => start(&name, &program),
            What::Show { name, window } => {
                gevrek_logging::Logging::new("gevrek-remote-window", log::LevelFilter::Info).init();
                gevrek_system::priority::for_the_desktop("gevrek-remote-window");
                let Some(here) = remote_windows::Shown::begin(&name, window)? else {
                    log::info!("a window of {name} is shown here already");
                    return Ok(());
                };
                let shown = window::show(&name, machines::get(&name)?, window, here);
                if let Err(error) = &shown {
                    log::error!("a window of {name} is not shown: {error:#}");
                }
                shown
            }
        }
    }

    /// The console takes a line, shows it as it is typed and knows Ctrl+C,
    /// until this goes. (A program that ran before may have left it without:
    /// then Enter ended no line, and a question was waited at for good.)
    #[cfg(windows)]
    struct Lines(isize, u32);

    #[cfg(windows)]
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetConsoleMode(console: isize, mode: *mut u32) -> i32;
        fn SetConsoleMode(console: isize, mode: u32) -> i32;
    }

    #[cfg(windows)]
    impl Lines {
        fn on() -> Option<Self> {
            use std::os::windows::io::AsRawHandle;
            const PROCESSED_LINE_ECHO: u32 = 0b111;
            /// Keys come as a terminal's sequences: Backspace would be one.
            const TERMINAL: u32 = 0x200;
            let console = std::io::stdin().as_raw_handle() as isize;
            let mut before = 0;
            // SAFETY: this program's own input, and a number that is filled.
            unsafe {
                if GetConsoleMode(console, &mut before) == 0 {
                    return None;
                }
                SetConsoleMode(console, before & !TERMINAL | PROCESSED_LINE_ECHO);
            }
            Some(Self(console, before))
        }
    }

    #[cfg(windows)]
    impl Drop for Lines {
        fn drop(&mut self) {
            // SAFETY: as above.
            unsafe { SetConsoleMode(self.0, self.1) };
        }
    }

    fn forget(name: &str) -> Result<()> {
        // (One that is broken can be forgotten as well.)
        let told = match machines::get(name) {
            Ok(machine) if machine.has_key() => {
                Control::new(&machine).and_then(|mut control| control.leave())
            }
            _ => Ok(()),
        };
        machines::forget(name)?;
        match told {
            Err(error) if !error.to_string().ends_with(CLIENT_IS_GONE) => println!(
                "{name} is forgotten here. It still has this machine among its clients, where it \
                 can be removed in gevrek studio: {error:#}"
            ),
            _ => println!("{name} is forgotten"),
        }
        Ok(())
    }

    /// How far it is, where somebody looks.
    fn progress(whole: u64) -> impl FnMut(u64) {
        let (mut went, mut said) = (0, 0);
        let seen = std::io::stderr().is_terminal();
        move |count| {
            went += count;
            let now = (went * 100).checked_div(whole).unwrap_or(100).min(100);
            if seen && now != said {
                said = now;
                eprint!("\r{now} %{}", if now == 100 { "\n" } else { "" });
            }
        }
    }

    /// The machine at that address is not known by another name.
    fn is_new(name: &str, reached: &line::Reached) -> Result<()> {
        match machines::with_fingerprint(&reached.fingerprint) {
            Some(known) if known != name => bail!("That machine is known already, as {known}"),
            _ => Ok(()),
        }
    }

    fn pair(name: &str, address: String) -> Result<()> {
        machines::check_name(name)?;
        if std::io::stdin().is_terminal() {
            print!("The code that is shown there: ");
            std::io::stdout().flush()?;
        }
        #[cfg(windows)]
        let _lines = Lines::on();
        let mut code = String::new();
        std::io::stdin().read_line(&mut code)?;
        let reached = line::reach(&address)?;
        is_new(name, &reached)?;
        let before = machines::get(name).ok();
        let mut machine = Machine {
            address,
            fingerprint: reached.fingerprint.clone(),
            password: String::new(),
        };
        let mut control = Control::pair(reached, code.trim())?;
        let same = before.filter(|one| one.has_key() && one.fingerprint == machine.fingerprint);
        if !control.introduce(&mut machine, same.map(|one| one.password))? {
            bail!("It knows the code, and gave this machine no key");
        }
        machines::keep(name, &machine)?;
        println!(
            "{name} is known now: {} windows are open there",
            control.windows.len()
        );
        Ok(())
    }

    fn add(name: &str, address: String, fingerprint: Option<String>) -> Result<()> {
        machines::check_name(name)?;
        let reached = line::reach(&address)?;
        is_new(name, &reached)?;
        let before = machines::get(name).ok();
        match fingerprint {
            Some(known) if !known.trim().eq_ignore_ascii_case(&reached.fingerprint) => bail!(
                "It shows another fingerprint, and is not added:\n{}",
                reached.fingerprint
            ),
            Some(_) => {}
            None => {
                println!(
                    "{address} answers. Its fingerprint:\n\n{}\n\ngevrek studio shows the same \
                     one there, on the page Remote desktop, if it is that machine.",
                    reached.fingerprint
                );
                if !std::io::stdin().is_terminal() {
                    bail!("Say with --fingerprint which one is right");
                }
                print!("Is it the same? [y/N] ");
                std::io::stdout().flush()?;
                #[cfg(windows)]
                let _lines = Lines::on();
                let mut answer = String::new();
                std::io::stdin().read_line(&mut answer)?;
                if !matches!(answer.trim(), "y" | "Y" | "yes") {
                    bail!("It is not added");
                }
            }
        }
        // (Not an argument: those are seen by every program.)
        let password = if std::io::stdin().is_terminal() {
            rpassword::prompt_password("The password of its remote desktop: ")?
        } else {
            let mut line = String::new();
            std::io::stdin().read_line(&mut line)?;
            line.trim_end_matches(['\r', '\n']).to_string()
        };
        let mut machine = Machine {
            address,
            fingerprint: reached.fingerprint.clone(),
            password,
        };
        drop(reached);
        // (Whether the password is right, and windows are shown.)
        let mut control = Control::new(&machine)?;
        let same = before.filter(|one| one.has_key() && one.fingerprint == machine.fingerprint);
        control.introduce(&mut machine, same.map(|one| one.password))?;
        machines::keep(name, &machine)?;
        println!(
            "{name} is known now: {} windows are open there",
            control.windows.len()
        );
        Ok(())
    }

    fn start(name: &str, meant: &str) -> Result<()> {
        let mut control = Control::to(name)?;
        let programs = programs(name, &mut control)?;
        let is = |text: &str| text.eq_ignore_ascii_case(meant);
        let part = meant.to_lowercase();
        let program = programs
            .iter()
            .find(|program| program.id == meant)
            .or_else(|| programs.iter().find(|program| is(&program.name)))
            .or_else(|| {
                programs
                    .iter()
                    .find(|program| program.name.to_lowercase().starts_with(&part))
            })
            .with_context(|| format!("No program there is called {meant}"))?;
        println!("{} is started", program.name);
        let window = control
            .start(&program.id, Duration::from_secs(20))?
            .context("It was started, but no new window came")?;
        open(name, &window)
    }

    /// Its programs, which the launcher finds from then on without asking.
    fn programs(name: &str, control: &mut Control) -> Result<Vec<RemoteProgram>> {
        let programs = control.programs()?;
        if let Err(error) = remote_windows::keep_programs(name, &programs) {
            eprintln!("The launcher will not know these programs: {error}");
        }
        Ok(programs)
    }

    fn watch(name: &str) -> Result<()> {
        // (Whoever asked has gone when the input ends.)
        std::thread::spawn(|| {
            let _ = std::io::copy(&mut std::io::stdin(), &mut std::io::sink());
            std::process::exit(0);
        });
        let say = |tell: &RemoteTell| -> Result<()> {
            let mut out = std::io::stdout().lock();
            writeln!(out, "{}", serde_json::to_string(tell)?)?;
            Ok(out.flush()?)
        };
        let told = Control::to(name).and_then(|mut control| loop {
            let windows = control.windows.clone();
            say(&RemoteTell::Windows { windows })?;
            control.changed()?;
        });
        let Err::<(), _>(error) = told else {
            return Ok(());
        };
        say(&RemoteTell::Refused {
            why: format!("{error:#}"),
        })
    }

    /// In a process of its own, which goes on when this one ends.
    fn open(name: &str, window: &RemoteWindow) -> Result<()> {
        if remote_windows::shown().contains(&(name.to_string(), window.window)) {
            println!("{} is shown here already", window.title);
            return Ok(());
        }
        let mut command = Command::new(std::env::current_exe()?);
        command
            .args(["show", name, &window.window.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        command.spawn().context("the window could not be opened")?;
        println!("{} is shown here", window.title);
        Ok(())
    }
}
