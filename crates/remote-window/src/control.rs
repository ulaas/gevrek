//! What is said about a machine's windows and programs: lines of JSON.

use crate::line::{sign_in, NotLetIn, Reached};
use crate::machines::{self, Machine};
use anyhow::{bail, Context, Result};
use gevrek_model::remote::{
    RemoteAsk, RemoteProgram, RemoteTell, RemoteWindow, PAIR_NAME, WINDOWS_NAME,
};
use gevrek_remote::line::{Reader, Writer};
use gevrek_remote::pairing;
use gevrek_remote::session::machine_name;
use std::io::{BufRead, BufReader, Read};
use std::time::{Duration, Instant};

const LONGEST: u64 = 16 << 20;

pub struct Control {
    reader: BufReader<Reader>,
    writer: Writer,
    /// As they were last told of.
    pub windows: Vec<RemoteWindow>,
}

impl Control {
    pub fn new(machine: &Machine) -> Result<Self> {
        let (reader, writer) = sign_in(machine, WINDOWS_NAME)?;
        Self::on(reader, writer, None)
    }

    /// To a machine that is not known yet, by the code that is shown there.
    /// Each side shows that it knows the code: no password is asked for, and
    /// no fingerprint has to be compared.
    pub fn pair(reached: Reached, code: &str) -> Result<Self> {
        let (said, shared) = pairing::come(code, &reached.fingerprint)?;
        let (reader, writer) = reached.sign_in(PAIR_NAME, &said)?;
        Self::on(reader, writer, Some(&shared))
    }

    fn on(reader: Reader, writer: Writer, paired: Option<&pairing::Shared>) -> Result<Self> {
        let mut control = Self {
            reader: BufReader::new(reader),
            writer,
            windows: Vec::new(),
        };
        if let Some(shared) = paired {
            let knows = match control.hear()? {
                RemoteTell::Paired { proof } => shared.is_there(&proof),
                _ => false,
            };
            if !knows {
                let why = "What answers there does not know the code: it is another machine. \
                           Nothing was said to it";
                return Err(NotLetIn(why.to_string()).into());
            }
        }
        control.until(|tell| matches!(tell, RemoteTell::Windows { .. }).then_some(()))?;
        Ok(control)
    }

    /// To a machine that is known, by its name. Where it was added by an
    /// older gevrek it gets its own key on the way.
    pub fn to(name: &str) -> Result<Self> {
        let mut machine = machines::get(name)?;
        let mut control = Self::new(&machine)?;
        if machine.has_key() || !control.introduce(&mut machine, None)? {
            return Ok(control);
        }
        machines::keep(name, &machine)?;
        // (Known by its key from the first moment.)
        Self::new(&machine)
    }

    /// Have this machine given a key of its own, in place of the password.
    /// `before`: the key it had. Whether there is one: an older gevrek gives
    /// none.
    pub fn introduce(&mut self, machine: &mut Machine, before: Option<String>) -> Result<bool> {
        self.ask(&RemoteAsk::Introduce {
            name: machine_name(),
            before,
        })?;
        loop {
            match self.hear()? {
                RemoteTell::Introduced { key } => {
                    machine.password = key;
                    return Ok(true);
                }
                RemoteTell::Refused { why } => {
                    log::info!("the password is kept, no key was given: {why}");
                    return Ok(false);
                }
                _ => {}
            }
        }
    }

    /// Have the other machine forget this one.
    pub fn leave(&mut self) -> Result<()> {
        self.ask(&RemoteAsk::Leave)?;
        self.until(|tell| matches!(tell, RemoteTell::Left).then_some(()))
    }

    fn hear(&mut self) -> Result<RemoteTell> {
        let mut line = Vec::new();
        (&mut self.reader)
            .take(LONGEST)
            .read_until(b'\n', &mut line)?;
        if line.last() != Some(&b'\n') {
            bail!("the other machine ended the line");
        }
        let tell = serde_json::from_slice(&line).context("it says what is not understood")?;
        if let RemoteTell::Windows { windows } = &tell {
            self.windows.clone_from(windows);
        }
        Ok(tell)
    }

    fn until<T>(&mut self, is: impl Fn(&RemoteTell) -> Option<T>) -> Result<T> {
        loop {
            let tell = self.hear()?;
            if let RemoteTell::Refused { why } = tell {
                bail!("{why}");
            }
            if let Some(answer) = is(&tell) {
                return Ok(answer);
            }
        }
    }

    fn ask(&mut self, ask: &RemoteAsk) -> Result<()> {
        let mut line = serde_json::to_vec(ask)?;
        line.push(b'\n');
        Ok(self.writer.send(&line)?)
    }

    pub fn programs(&mut self) -> Result<Vec<RemoteProgram>> {
        self.ask(&RemoteAsk::Programs)?;
        self.until(|tell| match tell {
            RemoteTell::Programs { programs } => Some(programs.clone()),
            _ => None,
        })
    }

    /// Wait, however long it takes, until the windows are others.
    pub fn changed(&mut self) -> Result<()> {
        self.reader.get_ref().patience(None)?;
        self.until(|tell| matches!(tell, RemoteTell::Windows { .. }).then_some(()))
    }

    /// Start a program and wait for a window that was not there before.
    pub fn start(&mut self, program: &str, most: Duration) -> Result<Option<RemoteWindow>> {
        let before: Vec<u64> = self.windows.iter().map(|window| window.window).collect();
        let began = Instant::now();
        self.ask(&RemoteAsk::Start {
            program: program.to_string(),
        })?;
        self.until(|tell| matches!(tell, RemoteTell::Started { .. }).then_some(()))?;
        loop {
            let new = |window: &&RemoteWindow| !before.contains(&window.window);
            if let Some(window) = self.windows.iter().find(new) {
                return Ok(Some(window.clone()));
            }
            let Some(left) = most.checked_sub(began.elapsed()) else {
                return Ok(None);
            };
            // (Nothing is said while nothing changes.)
            let left = left.max(Duration::from_millis(1));
            self.reader.get_ref().patience(Some(left))?;
            let heard = self.hear();
            self.reader
                .get_ref()
                .patience(Some(crate::line::PATIENCE))?;
            if let Err(error) = heard {
                use std::io::ErrorKind::{TimedOut, WouldBlock};
                match error.downcast_ref::<std::io::Error>() {
                    Some(error) if matches!(error.kind(), TimedOut | WouldBlock) => {
                        return Ok(None);
                    }
                    _ => return Err(error),
                }
            }
        }
    }

    /// Ask a window to close. An answer comes only where that is refused;
    /// the window's going is the other one.
    pub fn close(&mut self, window: u64) -> Result<()> {
        self.ask(&RemoteAsk::Close { window })?;
        self.until(|tell| match tell {
            RemoteTell::Windows { windows } => windows
                .iter()
                .all(|other| other.window != window)
                .then_some(()),
            _ => None,
        })
    }

    /// The window meant by its number, or by a part of its title or of its
    /// program's name that no other has.
    pub fn find(&self, meant: &str) -> Result<&RemoteWindow> {
        if let Some(window) = meant
            .parse()
            .ok()
            .and_then(|number: u64| self.windows.iter().find(|window| window.window == number))
        {
            return Ok(window);
        }
        let part = meant.to_lowercase();
        let has = |text: &str| text.to_lowercase().contains(&part);
        let mut found = self
            .windows
            .iter()
            .filter(|window| has(&window.title) || has(&window.app));
        match (found.next(), found.next()) {
            (Some(window), None) => Ok(window),
            (None, _) => bail!("No window there is called {meant}"),
            _ => bail!("More than one window there is called {meant}: say its number"),
        }
    }
}
