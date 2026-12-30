//! gevrek-remote: the remote desktop's program. The window manager starts
//! it where `desktop.remote.enabled` says so, tells it the settings (a line
//! of JSON on its input for each change) and is told how it is (a line on
//! its output). It ends when its input does, so never outlives gevrek.
//!
//! `gevrek-remote --set-password` reads a password from its input and keeps
//! it, as gevrek studio does: for a machine that is set up from afar.

#[cfg(not(any(windows, target_os = "linux")))]
fn main() {
    eprintln!("gevrek-remote runs on Windows and Linux; macOS has a remote desktop of its own.");
    std::process::exit(1);
}

#[cfg(any(windows, target_os = "linux"))]
fn main() -> anyhow::Result<()> {
    if std::env::args().any(|argument| argument == "--version") {
        println!("gevrek-remote {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if std::env::args().any(|argument| argument == "--set-password") {
        // (From the input, not the command line: that is seen by every
        // program, and kept by the shell.)
        let mut password = String::new();
        std::io::stdin().read_line(&mut password)?;
        let password = password.trim_end_matches(['\r', '\n']);
        if let Some(why) = gevrek_system::remote_secret::refused(password) {
            anyhow::bail!("{why}");
        }
        gevrek_system::remote_secret::set_password(password)?;
        println!("The remote desktop's password is set.");
        return Ok(());
    }
    if std::io::IsTerminal::is_terminal(&std::io::stdin()) {
        eprintln!(
            "gevrek-remote is started by gevrek: switch the remote desktop on in gevrek studio."
        );
        std::process::exit(2);
    }
    gevrek_logging::Logging::new("gevrek-remote", log::LevelFilter::Info).init();
    gevrek_system::priority::for_the_desktop("gevrek-remote");
    gevrek_remote::server::run(std::io::stdout())
}
