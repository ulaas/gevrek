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
    use gevrek_model::remote::RemoteWindow;
    use gevrek_remote_window::control::Control;
    use gevrek_remote_window::machines::{self, Machine};
    use gevrek_remote_window::{line, window};
    use std::io::{IsTerminal, Write};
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
        },
        /// The machines that are known
        Machines,
        /// Forget a machine and its password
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
        #[command(hide = true)]
        Show { name: String, window: u64 },
    }

    pub fn main() -> Result<()> {
        match Cli::parse().what {
            What::Add {
                name,
                address,
                fingerprint,
            } => add(&name, address, fingerprint),
            What::Machines => {
                let names = machines::names();
                if names.is_empty() {
                    println!("No machine is known: gevrek remote add <name> <address>");
                }
                for name in names {
                    println!("{name}\t{}", machines::get(&name)?.address);
                }
                Ok(())
            }
            What::Forget { name } => {
                machines::forget(&name)?;
                println!("{name} is forgotten, and its password");
                Ok(())
            }
            What::Windows { name, json } => {
                let control = Control::new(&machines::get(&name)?)?;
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
                let control = Control::new(&machines::get(&name)?)?;
                open(&name, control.find(&window)?)
            }
            What::Close { name, window } => {
                let mut control = Control::new(&machines::get(&name)?)?;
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
                let programs = Control::new(&machines::get(&name)?)?.programs()?;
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
                let shown = window::show(&name, machines::get(&name)?, window);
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

    fn add(name: &str, address: String, fingerprint: Option<String>) -> Result<()> {
        machines::check_name(name)?;
        let reached = line::reach(&address)?;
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
        let machine = Machine {
            address,
            fingerprint: reached.fingerprint.clone(),
            password,
        };
        drop(reached);
        // (Whether the password is right, and windows are shown.)
        let control = Control::new(&machine)?;
        machines::keep(name, &machine)?;
        println!(
            "{name} is known now: {} windows are open there",
            control.windows.len()
        );
        Ok(())
    }

    fn start(name: &str, meant: &str) -> Result<()> {
        let mut control = Control::new(&machines::get(name)?)?;
        let programs = control.programs()?;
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

    /// In a process of its own, which goes on when this one ends.
    fn open(name: &str, window: &RemoteWindow) -> Result<()> {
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
