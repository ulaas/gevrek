//! Extensions that answer by a program of their own: a WebAssembly file
//! beside their `gevrek.toml`.
//!
//! ```toml
//! schema = 1
//! slug = "issues"
//! title = "Issues"
//! plugin = "issues.wasm"
//!
//! [access]
//! storage = true
//! secrets = ["token"]
//! internet = ["api.example.org"]
//! clipboard = true
//! windows = true
//!
//! [[commands]]
//! name = "mine"
//! title = "My issues"
//! word = "issues"
//! card = true
//! ```
//!
//! The program has no files, no network, no clock and no other program: one
//! door leads out (`gevrek.ask`), and behind it stands what the person
//! agreed to when it was installed. It agrees to what was shown: a program
//! or a `gevrek.toml` that is another since then does not run. Each question
//! is put to a program begun anew, with a limit on its memory and its work.
//!
//! Questions and answers are JSON (`docs/PLUGINS.md` has them).

use crate::text::one_line;
use crate::tools::{Act, Found, Job, Sign, Told};
use crate::web;
use gevrek_model::command::DispatchCommand;
use jiff::ZonedDateTime;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};
use wasmi::{
    Caller, CompilationMode, Config, Engine, Extern, Linker, Memory, Module, Store, StoreLimits,
    StoreLimitsBuilder, TypedFunc,
};

/// The most a program's file may have.
const FILE: u64 = 16 << 20;
/// The most memory a program may have.
const MEMORY: usize = 64 << 20;
/// The most work for one question, in wasmi's measure: about as many steps.
/// That is a second or a few.
const WORK: u64 = if cfg!(test) { 5_000_000 } else { 1_000_000_000 };
/// The longest text that goes in or out at a time.
const TEXT: usize = 5 << 20;
/// So often it may come to the door for one question, and so often for the
/// network; after so long nothing more is fetched.
const ASKS: u32 = 500;
const FETCHES: u32 = 8;
const LONGEST: Duration = Duration::from_secs(30);
/// The most one keeps.
const KEPT: usize = 1 << 20;
/// The most lines of an answer, and letters in one.
const LINES: usize = 100;
const LETTERS: usize = 300;
/// The most files and bytes of an extension that is installed.
const FILES: usize = 1000;
const FOLDER: u64 = 64 << 20;

/// What a program asks to be allowed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Access {
    /// It keeps data of its own.
    pub storage: bool,
    /// What the person gives it to keep, by name: a key, a password.
    pub secrets: Vec<String>,
    /// The machines it may ask, each by its whole name.
    pub internet: Vec<String>,
    /// It reads what was copied last, and has texts copied.
    pub clipboard: bool,
    /// It sees the windows, and has them moved and arranged.
    pub windows: bool,
}

impl Access {
    /// What is wrong with what is written, if anything.
    fn wrong(&self) -> Option<String> {
        let is_name = |name: &&String| {
            !name.is_empty()
                && name.len() <= 64
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "_-".contains(c))
        };
        if let Some(name) = self.secrets.iter().find(|name| !is_name(name)) {
            return Some(format!("{name:?} is no name for a secret"));
        }
        let host = self.internet.iter().find(|host| !is_host(host))?;
        Some(format!(
            "{host:?} is no machine's whole name, such as api.example.org"
        ))
    }

    /// Each as the person is asked about it.
    pub fn said(&self) -> Vec<String> {
        let mut said = Vec::new();
        if self.storage {
            said.push("keep data of its own on this machine".to_string());
        }
        if !self.secrets.is_empty() {
            let names = self.secrets.join(", ");
            said.push(format!("use what you give it to keep: {names}"));
        }
        if !self.internet.is_empty() {
            said.push(format!(
                "send to and fetch from {} (what you type for it, and all else it may see, can go there)",
                self.internet.join(", ")
            ));
        }
        if self.clipboard {
            said.push("read what you copied last, and copy texts".to_string());
        }
        if self.windows {
            said.push(
                "see your windows and their titles, and focus, move and arrange them".to_string(),
            );
        }
        if said.is_empty() {
            said.push("answer in the launcher, and nothing else".to_string());
        }
        said
    }
}

/// A name such as `api.example.org`: no number of a machine, no single word
/// (`localhost`, a machine at home), nothing that stands for many.
fn is_host(host: &str) -> bool {
    let parts: Vec<&str> = host.split('.').collect();
    host.len() <= 253
        && parts.len() >= 2
        && parts.iter().all(|part| {
            !part.is_empty()
                && !part.starts_with('-')
                && !part.ends_with('-')
                && part
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        })
        && parts
            .last()
            .is_some_and(|last| last.starts_with(|c: char| c.is_ascii_lowercase()))
        && !matches!(
            parts.last(),
            Some(&("local" | "localhost" | "internal" | "lan" | "home" | "arpa"))
        )
}

/// Whether an address is a page of one of these machines: `https`, and the
/// name alone between the strokes (no other port, nobody's name before it).
fn is_of(address: &str, hosts: &[String]) -> bool {
    let Some(rest) = address.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    address.len() <= 8000
        && !address.contains(|c: char| c.is_whitespace() || c.is_control() || c == '\\')
        && hosts.iter().any(|known| known.eq_ignore_ascii_case(host))
}

/// An extension's program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plugin {
    pub slug: String,
    pub title: String,
    /// The name of its file, in its folder.
    pub file: String,
}

/// What a program can be told of the desktop, where it may know.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct World {
    pub copied: String,
    pub windows: Value,
    /// Other machines may be asked at all.
    pub online: bool,
}

// What was agreed to.

fn held<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(|error| error.into_inner())
}

/// One at a time reads and writes what is kept.
static KEEPING: Mutex<()> = Mutex::new(());

fn agreed_file(state: &Path) -> PathBuf {
    state.join("extensions.json")
}

fn agreed(state: &Path) -> BTreeMap<String, String> {
    std::fs::read(agreed_file(state))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Whether the person agreed to an extension of this name once. (Whether it
/// is still that one is looked at as it is run.)
pub fn is_agreed(state: &Path, slug: &str) -> bool {
    !state.as_os_str().is_empty() && agreed(state).contains_key(slug)
}

fn agree(state: &Path, slug: &str, sum: Option<String>) -> Result<(), String> {
    let _one = held(&KEEPING);
    let mut all = agreed(state);
    match sum {
        Some(sum) => all.insert(slug.to_string(), sum),
        None => all.remove(slug),
    };
    let text = serde_json::to_string_pretty(&all).map_err(|error| error.to_string())?;
    crate::write_private(&agreed_file(state), &text).map_err(|error| error.to_string())
}

/// What tells one `gevrek.toml` and one program from every other.
fn sum_of(manifest: &[u8], program: &[u8]) -> String {
    let mut sum = Sha256::new();
    sum.update((manifest.len() as u64).to_le_bytes());
    sum.update(manifest);
    sum.update(program);
    sum.finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn own_folder(state: &Path, slug: &str) -> PathBuf {
    state.join("extensions").join(slug)
}

type Kept = BTreeMap<String, String>;

fn kept(file: &Path) -> Result<Kept, String> {
    match std::fs::read(file) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|error| error.to_string()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Kept::new()),
        Err(error) => Err(error.to_string()),
    }
}

/// Keep a value under a name, or (none) forget it.
fn keep(file: &Path, name: &str, value: Option<String>) -> Result<(), String> {
    let _one = held(&KEEPING);
    let mut all = kept(file)?;
    match value {
        Some(value) => all.insert(name.to_string(), value),
        None => all.remove(name),
    };
    let text = serde_json::to_string(&all).map_err(|error| error.to_string())?;
    if text.len() > KEPT {
        return Err("it keeps too much already".to_string());
    }
    crate::write_private(file, &text).map_err(|error| error.to_string())
}

// The program, as it runs.

struct Host {
    access: Access,
    folder: PathBuf,
    world: World,
    title: String,
    limits: StoreLimits,
    asks: u32,
    fetches: u32,
    begun: Instant,
    /// An answer is being handed in: the program is asked for room only.
    handing: bool,
}

/// A command that a program may give: of windows, workspaces and how they
/// lie. Nothing that starts a program, closes a window, ends gevrek, reads
/// or writes a file, answers a question or types for the person.
fn is_allowed(command: &DispatchCommand) -> bool {
    use DispatchCommand as C;
    matches!(
        command,
        C::FocusNext
            | C::FocusPrevious
            | C::FocusLast
            | C::FocusWindow { .. }
            | C::FocusDirection { .. }
            | C::SwapNext
            | C::SwapPrevious
            | C::SwapDirection { .. }
            | C::MoveActive { .. }
            | C::MoveWindow { .. }
            | C::ResizeActive { .. }
            | C::ResizeWindow { .. }
            | C::MinimizeActive
            | C::SetWindowMinimized { .. }
            | C::ToggleMaximized
            | C::ToggleFullscreen
            | C::ToggleWindowFullscreen { .. }
            | C::TogglePinned
            | C::ToggleWindowPinned { .. }
            | C::SetPinned { .. }
            | C::SetWindowPinned { .. }
            | C::ToggleFloating
            | C::ToggleWindowFloating { .. }
            | C::SetFloating { .. }
            | C::SetWindowFloating { .. }
            | C::CenterActive
            | C::CenterWindow { .. }
            | C::RaiseActive
            | C::RaiseWindow { .. }
            | C::LowerActive
            | C::LowerWindow { .. }
            | C::SwitchWorkspaceSelector { .. }
            | C::MoveToWorkspaceSelector { .. }
            | C::MoveToWorkspaceAndFollow { .. }
            | C::MoveWindowToWorkspace { .. }
            | C::MoveWindowToWorkspaceAndFollow { .. }
            | C::RenameWorkspace { .. }
            | C::FocusMonitor { .. }
            | C::FocusMonitorWorkspace { .. }
            | C::MoveWorkspaceToMonitor { .. }
            | C::MoveWindowToMonitor { .. }
            | C::MoveWindowToMonitorAndFollow { .. }
            | C::Retile
            | C::NewWorkspace { .. }
            | C::CycleNextLayout
            | C::CyclePreviousLayout
            | C::SetLayout { .. }
            | C::SetLayoutRatio { .. }
            | C::RotateLayout
            | C::FlipLayout { .. }
            | C::ToggleMonocle
            | C::PromoteToMaster
            | C::ToggleGroup
            | C::ToggleWindowGroup { .. }
            | C::CycleGroupNext
            | C::CycleGroupPrevious
            | C::ShowDesktop { .. }
    )
}

/// A command as it is written in an answer, where it may be given. What goes
/// on is what was read, not what was written.
fn command_of(written: &Value, access: &Access) -> Result<Value, String> {
    if !access.windows {
        return Err("it may not arrange windows".to_string());
    }
    let command: DispatchCommand =
        serde_json::from_value(written.clone()).map_err(|error| error.to_string())?;
    if !is_allowed(&command) {
        return Err(format!(
            "an extension may not give the command {}",
            written["command"]
        ));
    }
    serde_json::to_value(&command).map_err(|error| error.to_string())
}

impl Host {
    fn storage(&self) -> Result<PathBuf, String> {
        if self.access.storage {
            Ok(self.folder.join("storage.json"))
        } else {
            Err("it may not keep anything".to_string())
        }
    }

    /// What the program asks at the door.
    fn answer(&mut self, asked: &Value) -> Result<Value, String> {
        self.asks += 1;
        if self.asks > ASKS || self.begun.elapsed() > LONGEST {
            return Err("it asked too often".to_string());
        }
        let text = |name: &str| {
            asked[name]
                .as_str()
                .ok_or_else(|| format!("{name:?} is no text, or not there"))
        };
        match text("do")? {
            "now" => Ok(json!(ZonedDateTime::now().to_string())),
            "log" => {
                log::debug!("the extension {}: {}", self.title, short(text("text")?));
                Ok(Value::Null)
            }
            "storage.get" => Ok(json!(kept(&self.storage()?)?.get(text("key")?))),
            "storage.keys" => Ok(json!(kept(&self.storage()?)?.keys().collect::<Vec<_>>())),
            "storage.set" => {
                let value = text("value")?.to_string();
                keep(&self.storage()?, text("key")?, Some(value)).map(|()| Value::Null)
            }
            "storage.remove" => keep(&self.storage()?, text("key")?, None).map(|()| Value::Null),
            "secret" => {
                let name = text("name")?;
                if !self.access.secrets.iter().any(|known| known == name) {
                    return Err(format!("its gevrek.toml names no secret {name:?}"));
                }
                Ok(json!(kept(&self.folder.join("secrets.json"))?.get(name)))
            }
            "clipboard" if self.access.clipboard => Ok(json!(self.world.copied)),
            "clipboard" => Err("it may not read the clipboard".to_string()),
            "windows" if self.access.windows => Ok(self.world.windows.clone()),
            "windows" => Err("it may not see the windows".to_string()),
            "fetch" => self.fetch(asked, text("address")?),
            other => Err(format!("{other:?} is nothing that can be asked for")),
        }
    }

    fn fetch(&mut self, asked: &Value, address: &str) -> Result<Value, String> {
        if !is_of(address, &self.access.internet) {
            return Err(format!("it may not ask {}", short(address)));
        }
        if !self.world.online {
            return Err("gevrek is set to ask no other machine".to_string());
        }
        self.fetches += 1;
        let left = LONGEST.saturating_sub(self.begun.elapsed());
        if self.fetches > FETCHES || left.is_zero() {
            return Err("it fetched too much for one question".to_string());
        }
        let headers: Vec<(String, String)> = match &asked["headers"] {
            Value::Null => Vec::new(),
            Value::Object(headers) => headers
                .iter()
                .map(|(name, value)| {
                    let value = value.as_str().ok_or("a header is no text")?;
                    Ok((name.clone(), value.to_string()))
                })
                .collect::<Result<_, String>>()?,
            _ => return Err("the headers are no names with texts".to_string()),
        };
        let method = asked["method"].as_str().unwrap_or("GET");
        let (status, body) = web::fetch(address, method, &headers, asked["body"].as_str(), left)?;
        Ok(json!({"status": status, "body": body}))
    }
}

fn wrong(why: impl Into<String>) -> wasmi::Error {
    wasmi::Error::new(why.into())
}

fn memory_of(caller: &Caller<'_, Host>) -> Result<Memory, wasmi::Error> {
    caller
        .get_export("memory")
        .and_then(Extern::into_memory)
        .ok_or_else(|| wrong("it has no memory to read"))
}

/// A place and a length, as the two halves of a number.
fn halves(both: i64) -> (usize, usize) {
    let both = both as u64;
    ((both >> 32) as usize, (both & 0xffff_ffff) as usize)
}

/// What the program says at the door, and what it is told.
fn door(mut caller: Caller<'_, Host>, at: i32, length: i32) -> Result<i64, wasmi::Error> {
    // (Asked for room it may not ask in turn: that would go on for ever.)
    if caller.data().handing {
        return Err(wrong("it asked while it was asked for room"));
    }
    let length = length as u32 as usize;
    if length > TEXT {
        return Err(wrong("it said too much"));
    }
    let memory = memory_of(&caller)?;
    let mut bytes = vec![0; length];
    memory
        .read(&caller, at as u32 as usize, &mut bytes)
        .map_err(|_| wrong("it named a place outside its memory"))?;
    let said = serde_json::from_slice::<Value>(&bytes)
        .map_err(|error| error.to_string())
        .and_then(|asked| caller.data_mut().answer(&asked));
    let said = match said {
        Ok(answer) => json!({"ok": answer}),
        Err(why) => json!({"error": why}),
    };
    let room = caller
        .get_export("gevrek_room")
        .and_then(Extern::into_func)
        .and_then(|room| room.typed::<i32, i32>(&caller).ok())
        .ok_or_else(|| wrong("it has no gevrek_room"))?;
    let text = said.to_string();
    caller.data_mut().handing = true;
    let at = room.call(&mut caller, text.len() as i32)?;
    caller.data_mut().handing = false;
    memory
        .write(&mut caller, at as u32 as usize, text.as_bytes())
        .map_err(|_| wrong("it gave room outside its memory"))?;
    Ok(((u64::from(at as u32) << 32) | text.len() as u64) as i64)
}

/// Put a question to a program: in a memory of its own that is gone with the
/// answer.
fn run(program: &[u8], host: Host, question: &Value) -> Result<Value, String> {
    let mut config = Config::default();
    config
        .consume_fuel(true)
        .compilation_mode(CompilationMode::LazyTranslation);
    let engine = Engine::new(&config);
    let module = Module::new(&engine, program).map_err(|error| error.to_string())?;
    let title = host.title.clone();
    let mut store = Store::new(&engine, host);
    store.limiter(|host| &mut host.limits);
    store.set_fuel(WORK).map_err(|error| error.to_string())?;
    let said = |error: wasmi::Error| match error.as_trap_code() {
        Some(wasmi::TrapCode::OutOfFuel) => format!("{title} took too long and was ended"),
        _ => format!("{title} fell over: {}", short(&error.to_string())),
    };
    let mut linker = Linker::new(&engine);
    linker
        .func_wrap("gevrek", "ask", door)
        .map_err(|error| error.to_string())?;
    let instance = linker
        .instantiate_and_start(&mut store, &module)
        .map_err(said)?;
    let missing = |name: &str| format!("{title} is no extension's program: it has no {name}");
    let memory = instance
        .get_memory(&store, "memory")
        .ok_or_else(|| missing("memory"))?;
    let room: TypedFunc<i32, i32> = instance
        .get_typed_func(&store, "gevrek_room")
        .map_err(|_| missing("gevrek_room"))?;
    let asked: TypedFunc<(i32, i32), i64> = instance
        .get_typed_func(&store, "gevrek_asked")
        .map_err(|_| missing("gevrek_asked"))?;
    let text = question.to_string();
    store.data_mut().handing = true;
    let at = room.call(&mut store, text.len() as i32).map_err(said)?;
    store.data_mut().handing = false;
    memory
        .write(&mut store, at as u32 as usize, text.as_bytes())
        .map_err(|_| format!("{title} gave room outside its memory"))?;
    let both = asked
        .call(&mut store, (at, text.len() as i32))
        .map_err(said)?;
    let (at, length) = halves(both);
    if length > TEXT {
        return Err(format!("{title} said too much"));
    }
    let mut bytes = vec![0; length];
    memory
        .read(&store, at, &mut bytes)
        .map_err(|_| format!("{title} named a place outside its memory"))?;
    serde_json::from_slice(&bytes)
        .map_err(|error| format!("{title} did not answer in JSON: {error}"))
}

/// The bytes of a file, where it is not too large.
fn bytes_of(file: &Path, most: u64) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let told = |error: std::io::Error| format!("{}: {error}", file.display());
    let mut bytes = Vec::new();
    std::fs::File::open(file)
        .map_err(told)?
        .take(most + 1)
        .read_to_end(&mut bytes)
        .map_err(told)?;
    if bytes.len() as u64 > most {
        return Err(format!("{} is too large", file.display()));
    }
    Ok(bytes)
}

/// Put a question to an extension's program, if it is the one the person
/// agreed to; with the access its `gevrek.toml` names.
fn put(
    plugin: &Plugin,
    folder: &Path,
    state: &Path,
    world: World,
    question: &Value,
) -> Result<(Value, Access), String> {
    // (Read once: what is looked at is what runs.)
    let manifest = bytes_of(&folder.join("gevrek.toml"), FILE)?;
    let program = bytes_of(&folder.join(&plugin.file), FILE)?;
    if agreed(state).get(&plugin.slug) != Some(&sum_of(&manifest, &program)) {
        return Err(format!(
            "{} is another than the one you agreed to: see {}",
            plugin.title,
            how_to_agree(folder)
        ));
    }
    let access = access_of(&manifest)?;
    let host = Host {
        access: access.clone(),
        folder: own_folder(state, &plugin.slug),
        world,
        title: plugin.title.clone(),
        limits: StoreLimitsBuilder::new()
            .memory_size(MEMORY)
            .memories(1)
            .tables(4)
            .table_elements(100_000)
            .instances(1)
            .build(),
        asks: 0,
        fetches: 0,
        begun: Instant::now(),
        handing: false,
    };
    Ok((run(&program, host, question)?, access))
}

fn access_of(manifest: &[u8]) -> Result<Access, String> {
    #[derive(Deserialize)]
    struct Written {
        #[serde(default)]
        access: Access,
    }
    let text = std::str::from_utf8(manifest).map_err(|error| error.to_string())?;
    let written: Written = toml::from_str(text).map_err(|error| error.to_string())?;
    match written.access.wrong() {
        Some(why) => Err(why),
        None => Ok(written.access),
    }
}

/// The command that shows what an extension asks for.
pub fn how_to_agree(folder: &Path) -> String {
    format!("gevrek ext install \"{}\"", folder.display())
}

/// A text on one line, without the marks that move the cursor of a terminal
/// or turn the order of the letters round: by those a question could show
/// something else than it asks.
fn plain(text: &str) -> String {
    let turns = |c: char| matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let line = one_line(text);
    line.chars()
        .filter(|c| !c.is_control() && !turns(*c))
        .collect()
}

/// Such a text, not longer than is shown.
fn short(text: &str) -> String {
    let line = plain(text);
    match line.char_indices().nth(LETTERS) {
        Some((at, _)) => format!("{}\u{2026}", &line[..at]),
        None => line,
    }
}

/// One question of one command.
#[derive(Debug, Clone, PartialEq)]
pub struct Question {
    pub plugin: Plugin,
    pub folder: PathBuf,
    /// The command, by its name and its title.
    pub command: String,
    pub title: String,
    pub typed: String,
    pub world: World,
}

impl Question {
    fn put(&self, state: &Path, ask: &str, chosen: &str) -> Result<(Value, Access), String> {
        let mut question = json!({
            "version": 1,
            "ask": ask,
            "command": self.command,
            "typed": self.typed,
        });
        if !chosen.is_empty() {
            question["chosen"] = json!(chosen);
        }
        let (answer, access) = put(
            &self.plugin,
            &self.folder,
            state,
            self.world.clone(),
            &question,
        )?;
        match answer["error"].as_str() {
            Some(why) => Err(short(why)),
            None => Ok((answer, access)),
        }
    }

    /// The lines it has for what was typed (`list`), or for a card (`card`).
    pub fn lines(&self, state: &Path, ask: &str) -> Result<Vec<Found>, String> {
        let (answer, access) = self.put(state, ask, "")?;
        Ok(self.found(&answer, &access))
    }

    /// A line of it was chosen that it carries out itself.
    pub fn run(&self, state: &Path, chosen: &str) -> Result<Told, String> {
        let (answer, access) = self.put(state, "run", chosen)?;
        self.told(&answer, &access)
    }

    fn told(&self, answer: &Value, access: &Access) -> Result<Told, String> {
        if let Some(text) = answer["copy"].as_str() {
            if !access.clipboard {
                return Err(format!("{} may not copy", self.plugin.title));
            }
            return Ok(Told::Copy(text.to_string()));
        }
        if !answer["command"].is_null() {
            return command_of(&answer["command"], access).map(Told::Dispatch);
        }
        Ok(match answer["say"].as_str() {
            // (Under its own name: what it says is not gevrek's word.)
            Some(text) => Told::Say(self.plugin.title.clone(), short(text)),
            None => Told::Nothing,
        })
    }

    fn found(&self, answer: &Value, access: &Access) -> Vec<Found> {
        let lines = answer["lines"].as_array().into_iter().flatten();
        lines
            .filter_map(|line| {
                let line = line.as_object()?;
                let (act, refused) = match self.act(line, access) {
                    Ok(act) => (act, None),
                    Err(why) => (Act::Nothing, Some(why)),
                };
                let text = |name: &str| line.get(name).and_then(Value::as_str).unwrap_or("");
                let more = line.get("more").and_then(Value::as_array);
                Some(Found {
                    title: short(text("title")),
                    detail: refused.unwrap_or_else(|| short(text("detail"))),
                    sign: Sign::Script,
                    act,
                    more: more
                        .into_iter()
                        .flatten()
                        .take(8)
                        .filter_map(|one| {
                            let one = one.as_object()?;
                            let title = one.get("title")?.as_str()?;
                            Some((short(title), self.act(one, access).ok()?))
                        })
                        .collect(),
                    sure: line.get("sure").and_then(Value::as_bool) == Some(true),
                })
                .filter(|found| !found.title.is_empty())
            })
            .take(LINES)
            .collect()
    }

    /// What a line does, where the extension may have that done.
    fn act(&self, line: &Map<String, Value>, access: &Access) -> Result<Act, String> {
        let text = |name: &str| line.get(name).and_then(Value::as_str);
        if let Some(copy) = text("copy") {
            return if access.clipboard {
                Ok(Act::Copy(copy.to_string()))
            } else {
                Err("It may not copy".to_string())
            };
        }
        if let Some(address) = text("open") {
            return if is_of(address, &access.internet) {
                Ok(Act::Open(address.to_string()))
            } else {
                Err(format!("It may not open {}", short(address)))
            };
        }
        if let Some(typed) = text("type") {
            return Ok(Act::Type(format!("ext {} {}", self.title, short(typed))));
        }
        if let Some(command) = line.get("command") {
            return command_of(command, access).map(|command| Act::Dispatch(vec![command]));
        }
        Ok(match text("run") {
            Some(chosen) => Act::Do(Job::Plugin(Box::new(self.clone()), chosen.to_string())),
            None => Act::Nothing,
        })
    }
}

/// The windows as a program is told of them, out of the window manager's
/// state.
pub fn windows_of(state: &Value) -> Value {
    fn all<'a>(of: &'a Value, name: &str) -> impl Iterator<Item = &'a Value> {
        of[name].as_array().into_iter().flatten()
    }
    let mut found = Vec::new();
    for monitor in all(state, "monitors") {
        for workspace in all(monitor, "workspaces") {
            for window in all(workspace, "detailed_windows") {
                if window["is_border_window"] == true || !window["window_id"].is_u64() {
                    continue;
                }
                found.push(json!({
                    "id": window["window_id"],
                    "program": window["class"],
                    "title": window["title"],
                    "workspace": workspace["name"],
                    "focused": window["is_focused"] == true,
                }));
            }
        }
    }
    Value::Array(found)
}

// Installed, listed and taken off.

/// An extension as it lies in a folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Offer {
    pub slug: String,
    pub title: String,
    /// The titles of its commands.
    pub commands: Vec<String>,
    /// What it may do, as the person is told.
    pub may: Vec<String>,
    /// The names of what the person gives it to keep.
    pub secrets: Vec<String>,
    pub folder: PathBuf,
    /// It answers by a program of its own, which the person agrees to.
    pub plugin: bool,
    #[serde(skip)]
    sum: String,
}

/// Look at an extension before it is installed.
pub fn look(folder: &Path) -> Result<Offer, String> {
    let manifest = bytes_of(&folder.join("gevrek.toml"), FILE)?;
    let text = std::str::from_utf8(&manifest).map_err(|error| error.to_string())?;
    let (slug, title, file) = crate::packs::head(text)?;
    let commands = crate::packs::read(text, folder)?;
    let program = match &file {
        Some(file) => bytes_of(&folder.join(file), FILE)?,
        None => Vec::new(),
    };
    let access = access_of(&manifest)?;
    let mut may = if file.is_some() {
        access.said()
    } else {
        Vec::new()
    };
    may.extend(commands.iter().filter_map(|command| match &command.runs {
        crate::packs::Runs::Program(argv) => Some(format!(
            "start a program, with all your rights: {}",
            plain(&argv.join(" "))
        )),
        crate::packs::Runs::Address(url) => Some(format!("open {}", plain(url))),
        crate::packs::Runs::Plugin(..) => None,
    }));
    Ok(Offer {
        slug,
        title: short(&title),
        commands: commands
            .iter()
            .map(|command| short(&command.title))
            .collect(),
        may,
        secrets: access.secrets,
        folder: folder.to_path_buf(),
        plugin: file.is_some(),
        sum: sum_of(&manifest, &program),
    })
}

/// Every file of a folder below it; links are none of an extension's.
fn files_of(folder: &Path) -> Result<Vec<PathBuf>, String> {
    let mut found = Vec::new();
    let mut size = 0;
    let mut folders = vec![PathBuf::new()];
    while let Some(below) = folders.pop() {
        let entries = std::fs::read_dir(folder.join(&below)).map_err(|error| error.to_string())?;
        for entry in entries {
            let entry = entry.map_err(|error| error.to_string())?;
            let name = below.join(entry.file_name());
            let data = entry.metadata().map_err(|error| error.to_string())?;
            if data.is_symlink() {
                return Err(format!("{} is a link", name.display()));
            }
            if data.is_dir() {
                if entry.file_name() != ".git" {
                    folders.push(name);
                }
                continue;
            }
            size += data.len();
            found.push(name);
            if found.len() > FILES || size > FOLDER {
                return Err("the folder has too much in it for an extension".to_string());
            }
        }
    }
    Ok(found)
}

/// The folders of the extensions of this name that are there.
fn places_of(extensions: &Path, slug: &str) -> Vec<PathBuf> {
    crate::packs::folders(extensions)
        .into_iter()
        .filter(|folder| {
            let text = crate::packs::file_of(folder)
                .and_then(|file| std::fs::read_to_string(file).ok())
                .unwrap_or_default();
            crate::packs::head(&text).is_ok_and(|(known, ..)| known == slug)
        })
        .collect()
}

/// Whether an extension of this name is there.
pub fn is_there(extensions: &Path, slug: &str) -> bool {
    !places_of(extensions, slug).is_empty()
}

/// Put what was looked at, and agreed to, among the extensions. One that
/// lies there already is agreed to where it is.
pub fn install(offer: &Offer, extensions: &Path, state: &Path) -> Result<(), String> {
    let said = |error: std::io::Error| error.to_string();
    std::fs::create_dir_all(extensions).map_err(said)?;
    let from = std::fs::canonicalize(&offer.folder).map_err(said)?;
    let all = std::fs::canonicalize(extensions).map_err(said)?;
    if all.starts_with(&from) {
        return Err("that folder holds the extensions themselves".to_string());
    }
    let others: Vec<PathBuf> = places_of(extensions, &offer.slug)
        .into_iter()
        .filter(|place| std::fs::canonicalize(place).ok().as_ref() != Some(&from))
        .collect();
    let place = extensions.join(&offer.slug);
    if from.parent() == Some(&all) {
        if let Some(other) = others.first() {
            return Err(format!("{} has the same slug", other.display()));
        }
        if look(&from)?.sum != offer.sum {
            return Err("it changed while you were asked".to_string());
        }
    } else {
        if let Some(other) = others.iter().find(|other| **other != place) {
            return Err(format!("{} has the same slug", other.display()));
        }
        if place.symlink_metadata().is_ok() && others.is_empty() {
            return Err(format!("{} is there, and is another", place.display()));
        }
        let new = extensions.join(format!(".{}.new", offer.slug));
        let old = extensions.join(format!(".{}.old", offer.slug));
        for left in [&new, &old] {
            if left.symlink_metadata().is_ok() {
                std::fs::remove_dir_all(left).map_err(said)?;
            }
        }
        let copied = (|| {
            for name in files_of(&from)? {
                let to = new.join(&name);
                if let Some(folder) = to.parent() {
                    std::fs::create_dir_all(folder).map_err(said)?;
                }
                std::fs::copy(from.join(&name), to).map_err(said)?;
            }
            // (What is there now is what the person was shown.)
            if look(&new)?.sum != offer.sum {
                return Err("it changed while you were asked".to_string());
            }
            if !others.is_empty() {
                std::fs::rename(&place, &old).map_err(said)?;
            }
            std::fs::rename(&new, &place).map_err(|error| {
                let _ = std::fs::rename(&old, &place);
                said(error)
            })
        })();
        let _ = std::fs::remove_dir_all(&new);
        copied?;
        let _ = std::fs::remove_dir_all(&old);
    }
    if offer.plugin {
        agree(state, &offer.slug, Some(offer.sum.clone()))
    } else {
        agree(state, &offer.slug, None)
    }
}

/// The extensions that are there, and whether each may run.
pub fn listed(extensions: &Path, state: &Path) -> Vec<(Result<Offer, String>, PathBuf, bool)> {
    let agreed = agreed(state);
    crate::packs::folders(extensions)
        .into_iter()
        .filter(|folder| folder.join("gevrek.toml").is_file())
        .map(|folder| {
            let offer = look(&folder);
            let runs = offer
                .as_ref()
                .is_ok_and(|offer| !offer.plugin || agreed.get(&offer.slug) == Some(&offer.sum));
            (offer, folder, runs)
        })
        .collect()
}

/// Where an extension lies that is to be taken off.
pub fn place_of(extensions: &Path, slug: &str) -> Result<PathBuf, String> {
    places_of(extensions, slug)
        .into_iter()
        .next()
        .ok_or_else(|| format!("there is no extension {slug}"))
}

/// Take an extension off: its folder, what it kept, and that it was agreed
/// to.
pub fn remove(extensions: &Path, state: &Path, slug: &str) -> Result<(), String> {
    let place = place_of(extensions, slug)?;
    let data = place
        .symlink_metadata()
        .map_err(|error| error.to_string())?;
    if data.is_symlink() {
        return Err(format!(
            "{} is a link: take it away yourself",
            place.display()
        ));
    }
    agree(state, slug, None)?;
    let own = own_folder(state, slug);
    for folder in [own, place] {
        match std::fs::remove_dir_all(&folder) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                return Err(format!("{}: {error}", folder.display()))
            }
            _ => {}
        }
    }
    Ok(())
}

/// Give an extension something to keep, or (nothing) take it away.
pub fn give(
    extensions: &Path,
    state: &Path,
    slug: &str,
    name: &str,
    value: &str,
) -> Result<(), String> {
    let offer = look(&place_of(extensions, slug)?)?;
    if !offer.secrets.iter().any(|known| known == name) {
        return Err(format!("{slug} asks for no {name}"));
    }
    let file = own_folder(state, slug).join("secrets.json");
    keep(&file, name, (!value.is_empty()).then(|| value.to_string()))
}

#[cfg(test)]
mod tests;
