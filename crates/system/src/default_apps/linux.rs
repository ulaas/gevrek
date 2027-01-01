//! The defaults on Linux, by the MIME Applications specification.
//!
//! What is read is the zones' reading of the lists
//! ([`crate::zones::Associations`]); a choice is written into the
//! person's own list, `$XDG_CONFIG_HOME/mimeapps.list`, as GLib writes
//! one: the program is the type's default and is put first among the
//! programs added for it, and no longer among those removed. The lists
//! for this desktop alone beside it (`gevrek-mimeapps.list`) are read
//! before it: a default one of them names for the type is taken out, so
//! that the choice holds. The other lines of the files stay as they are.

use super::{Chosen, Handler, Kind};
use crate::zones::mime::MimeDatabase;
use crate::zones::{Associations, Places};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

const DEFAULTS: &str = "Default Applications";
const ADDED: &str = "Added Associations";
const REMOVED: &str = "Removed Associations";

/// What is known of the defaults now.
pub struct Table {
    mimes: MimeDatabase,
    associations: Associations,
    kinds: Vec<Kind>,
    /// The types the person's own lists name a default for.
    chosen: HashSet<String>,
    data_dirs: Vec<PathBuf>,
    locales: Vec<String>,
    defaults: RefCell<HashMap<String, Option<Handler>>>,
}

fn handler(program: crate::zones::Program) -> Handler {
    Handler {
        id: program.id,
        name: program.name,
    }
}

impl Table {
    /// Read the lists of the session this program runs in.
    pub fn load() -> Self {
        Self::at(Places::of_session(), crate::apps::locales())
    }

    /// Read the lists of these places.
    pub fn at(places: Places, locales: Vec<String>) -> Self {
        let data_dirs = places.all_data_dirs();
        let mimes = MimeDatabase::load(&data_dirs);
        let associations = Associations::load(&places, &locales);
        let mut chosen = HashSet::new();
        for path in own_lists(&places) {
            if let Ok(text) = std::fs::read_to_string(&path) {
                let file = ListFile::parse(&text);
                chosen.extend(file.keys(DEFAULTS));
            }
        }
        let mut table = Self {
            mimes,
            associations,
            kinds: Vec::new(),
            chosen,
            data_dirs,
            locales,
            defaults: RefCell::new(HashMap::new()),
        };
        let mut keys = table.associations.named_types();
        for role in super::roles() {
            keys.extend(role.keys.iter().map(|key| key.to_string()));
        }
        keys.sort();
        keys.dedup();
        table.kinds = keys.iter().map(|key| table.kind(key)).collect();
        log::debug!(
            "default applications: {} types read, {} chosen by the person",
            table.kinds.len(),
            table.chosen.len()
        );
        table
    }

    /// Every type a program can be chosen for, sorted by key.
    pub fn kinds(&self) -> &[Kind] {
        &self.kinds
    }

    /// A type as this table knows it, or as it is named where it does not.
    pub fn kind(&self, key: &str) -> Kind {
        if let Some(known) = self.kinds.iter().find(|kind| kind.key == key) {
            return known.clone();
        }
        let description = match key.strip_prefix("x-scheme-handler/") {
            Some(scheme) => format!("{scheme}: addresses"),
            None => description_of(&self.data_dirs, &self.locales, self.mimes.unaliased(key))
                .unwrap_or_default(),
        };
        Kind {
            key: key.to_string(),
            description,
            endings: self.mimes.patterns_of(key),
        }
    }

    /// The program that opens a type now.
    pub fn default_for(&self, key: &str) -> Option<Handler> {
        if let Some(known) = self.defaults.borrow().get(key) {
            return known.clone();
        }
        let found = self.associations.default_for(&self.mimes, key).map(handler);
        self.defaults
            .borrow_mut()
            .insert(key.to_string(), found.clone());
        found
    }

    /// The programs that can open a type, the default first.
    pub fn candidates(&self, key: &str) -> Vec<Handler> {
        self.associations
            .candidates(&self.mimes, key)
            .into_iter()
            .map(handler)
            .collect()
    }

    /// Whether the person chose the type's program (and it is not the
    /// system's choice that holds).
    pub fn chosen(&self, key: &str) -> bool {
        self.chosen.contains(key)
    }
}

/// The person's own lists, the one written to last: those for this
/// desktop alone are read before it.
fn own_lists(places: &Places) -> Vec<PathBuf> {
    let mut lists: Vec<PathBuf> = places
        .desktops
        .iter()
        .map(|desktop| places.config_home.join(format!("{desktop}-mimeapps.list")))
        .collect();
    lists.push(places.config_home.join("mimeapps.list"));
    lists
}

/// Make the program the default for the types.
pub fn choose(keys: &[String], handler: Option<&Handler>) -> std::io::Result<Chosen> {
    let handler = handler.ok_or_else(|| std::io::Error::other("no program was picked"))?;
    write_choice(&Places::of_session(), keys, Some(&handler.id))?;
    log::debug!("default applications: {} opens {keys:?} now", handler.id);
    Ok(Chosen::Set)
}

/// Take the person's choice for the types back: the system's default
/// holds again.
pub fn reset(keys: &[String]) -> std::io::Result<()> {
    write_choice(&Places::of_session(), keys, None)?;
    log::debug!("default applications: the person's choice for {keys:?} is taken back");
    Ok(())
}

/// Write a choice (`None`: take it back) into the lists of these places.
pub fn write_choice(places: &Places, keys: &[String], id: Option<&str>) -> std::io::Result<()> {
    let lists = own_lists(places);
    let (main, beside) = lists.split_last().expect("the main list is always there");
    for path in beside {
        let Ok(text) = std::fs::read_to_string(path) else {
            continue;
        };
        let mut file = ListFile::parse(&text);
        for key in keys {
            file.put(DEFAULTS, key, None);
        }
        if file.render() != text {
            write(path, &file.render())?;
        }
    }
    let text = match std::fs::read_to_string(main) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error),
    };
    let mut file = ListFile::parse(&text);
    for key in keys {
        match id {
            Some(id) => {
                file.put(DEFAULTS, key, Some(vec![id.to_string()]));
                let mut added = file.get(ADDED, key).unwrap_or_default();
                added.retain(|known| known != id);
                added.insert(0, id.to_string());
                file.put(ADDED, key, Some(added));
                if let Some(mut removed) = file.get(REMOVED, key) {
                    removed.retain(|known| known != id);
                    file.put(REMOVED, key, (!removed.is_empty()).then_some(removed));
                }
            }
            None => file.put(DEFAULTS, key, None),
        }
    }
    write(main, &file.render())
}

/// Write a file whole: into one beside it first, then put in its place,
/// so that a program reading it never sees half of it.
fn write(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let mut new = path.as_os_str().to_owned();
    new.push(".gevrek-new");
    let new = PathBuf::from(new);
    std::fs::write(&new, text)?;
    std::fs::rename(&new, path)?;
    log::debug!("default applications: {} written", path.display());
    Ok(())
}

/// What the shared MIME database calls a type: the `comment` of its
/// file (`<data>/mime/image/png.xml`), in the person's language where it
/// has one.
fn description_of(data_dirs: &[PathBuf], locales: &[String], mime: &str) -> Option<String> {
    if !mime.contains('/') || mime.contains("..") {
        return None;
    }
    let text = data_dirs.iter().find_map(|dir| {
        std::fs::read_to_string(dir.join("mime").join(format!("{mime}.xml"))).ok()
    })?;
    let mut plain = None;
    let mut localised: Vec<(usize, String)> = Vec::new();
    let mut rest = text.as_str();
    while let Some(start) = rest.find("<comment") {
        rest = &rest[start + "<comment".len()..];
        let Some(close) = rest.find('>') else { break };
        let attributes = &rest[..close];
        let Some(end) = rest.find("</comment>") else {
            break;
        };
        let body = unescape(rest[close + 1..end].trim());
        rest = &rest[end..];
        match attributes
            .split("xml:lang=\"")
            .nth(1)
            .and_then(|lang| lang.split('"').next())
        {
            None => {
                plain.get_or_insert(body);
            }
            Some(lang) => {
                if let Some(rank) = locales.iter().position(|locale| locale == lang) {
                    localised.push((rank, body));
                }
            }
        }
    }
    localised.sort_by_key(|(rank, _)| *rank);
    localised.into_iter().next().map(|(_, body)| body).or(plain)
}

fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// A `mimeapps.list` as lines, changed a key at a time: what is not
/// changed (comments, other groups, the order) stays as it was.
#[derive(Debug, Clone)]
struct ListFile {
    lines: Vec<String>,
}

impl ListFile {
    fn parse(text: &str) -> Self {
        Self {
            lines: text.lines().map(str::to_string).collect(),
        }
    }

    fn render(&self) -> String {
        let mut text = self.lines.join("\n");
        if !text.is_empty() {
            text.push('\n');
        }
        text
    }

    /// The lines of a group: from its heading to the next.
    fn group(&self, name: &str) -> Option<(usize, usize)> {
        let heading = format!("[{name}]");
        let start = self.lines.iter().position(|line| line.trim() == heading)?;
        let end = self.lines[start + 1..]
            .iter()
            .position(|line| line.trim_start().starts_with('['))
            .map_or(self.lines.len(), |at| start + 1 + at);
        Some((start, end))
    }

    fn line_of(&self, group: &str, key: &str) -> Option<usize> {
        let (start, end) = self.group(group)?;
        (start + 1..end).find(|&at| {
            self.lines[at]
                .split_once('=')
                .is_some_and(|(name, _)| name.trim() == key)
        })
    }

    fn keys(&self, group: &str) -> Vec<String> {
        let Some((start, end)) = self.group(group) else {
            return Vec::new();
        };
        self.lines[start + 1..end]
            .iter()
            .filter(|line| !line.trim_start().starts_with('#'))
            .filter_map(|line| line.split_once('='))
            .filter(|(_, value)| value.split(';').any(|id| !id.trim().is_empty()))
            .map(|(name, _)| name.trim().to_string())
            .collect()
    }

    fn get(&self, group: &str, key: &str) -> Option<Vec<String>> {
        let at = self.line_of(group, key)?;
        let (_, value) = self.lines[at].split_once('=')?;
        Some(
            value
                .split(';')
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .map(str::to_string)
                .collect(),
        )
    }

    /// Set a key of a group (`None`: take it out).
    fn put(&mut self, group: &str, key: &str, ids: Option<Vec<String>>) {
        let line = ids.map(|ids| format!("{key}={};", ids.join(";")));
        match (self.line_of(group, key), line) {
            (Some(at), Some(line)) => self.lines[at] = line,
            (Some(at), None) => {
                self.lines.remove(at);
            }
            (None, None) => {}
            (None, Some(line)) => match self.group(group) {
                Some((start, end)) => {
                    // After the group's last line that is not empty.
                    let at = (start + 1..end)
                        .rev()
                        .find(|&at| !self.lines[at].trim().is_empty())
                        .map_or(start + 1, |at| at + 1);
                    self.lines.insert(at, line);
                }
                None => {
                    if self
                        .lines
                        .last()
                        .is_some_and(|last| !last.trim().is_empty())
                    {
                        self.lines.push(String::new());
                    }
                    self.lines.push(format!("[{group}]"));
                    self.lines.push(line);
                }
            },
        }
    }
}

/// How a file is opened with a program: what to start, each with its
/// arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenedWith {
    pub commands: Vec<Vec<String>>,
    /// It wants a terminal to run in.
    pub terminal: bool,
}

/// The programs that say they open a file's type, the one that does first.
pub fn programs_for(file: &Path) -> Vec<Handler> {
    programs_among(&Places::of_session(), &crate::apps::locales(), file)
}

fn programs_among(places: &Places, locales: &[String], file: &Path) -> Vec<Handler> {
    let mimes = MimeDatabase::load(&places.all_data_dirs());
    let associations = Associations::load(places, locales);
    let found = associations.candidates(&mimes, &mimes.of_file(file));
    found.into_iter().map(handler).collect()
}

/// How a file is opened with one of them.
pub fn opened_with(id: &str, file: &Path) -> Result<OpenedWith, String> {
    opened_among(&Places::of_session(), &crate::apps::locales(), id, file)
}

fn opened_among(
    places: &Places,
    locales: &[String],
    id: &str,
    file: &Path,
) -> Result<OpenedWith, String> {
    let program = Associations::load(places, locales)
        .program(id)
        .ok_or_else(|| format!("{id} is not installed any more"))?;
    let app = &program.app;
    let opened = crate::apps::Opened {
        file: file.to_string_lossy().into_owned(),
        address: crate::zones::uris::uri_of(file),
    };
    let commands =
        crate::apps::commands_for(&program.exec, &app.name, &app.icon, &app.entry, &[opened]);
    if commands.is_empty() {
        return Err(format!("{} does not say how it opens a file", app.name));
    }
    Ok(OpenedWith {
        commands,
        terminal: app.terminal,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(folder: &Path, id: &str, name: &str, mimes: &str) {
        std::fs::create_dir_all(folder).expect("a folder");
        std::fs::write(
            folder.join(id),
            format!("[Desktop Entry]\nType=Application\nName={name}\nExec=/bin/true %u\nMimeType={mimes}\n"),
        )
        .expect("an entry");
    }

    fn root() -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "gevrek-default-apps-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|elapsed| elapsed.as_nanos())
                .unwrap_or_default()
        ));
        std::fs::create_dir_all(&root).expect("a root");
        root
    }

    #[test]
    fn a_choice_is_written_beside_what_the_file_had() {
        let text = "# mine\n[Added Associations]\ntext/plain=a.desktop;\n\n[Default Applications]\nimage/png=b.desktop;\n";
        let mut file = ListFile::parse(text);
        file.put(
            DEFAULTS,
            "x-scheme-handler/https",
            Some(vec!["c.desktop".into()]),
        );
        file.put(DEFAULTS, "image/png", None);
        file.put(REMOVED, "text/plain", Some(vec!["d.desktop".into()]));
        assert_eq!(
            file.render(),
            "# mine\n[Added Associations]\ntext/plain=a.desktop;\n\n[Default Applications]\nx-scheme-handler/https=c.desktop;\n\n[Removed Associations]\ntext/plain=d.desktop;\n"
        );
        assert_eq!(file.keys(DEFAULTS), vec!["x-scheme-handler/https"]);
    }

    #[test]
    fn a_file_is_opened_with_a_program_of_its_type() {
        let root = root();
        let places = Places::under(&root);
        let system = places.data_dirs[0].join("applications");
        entry(&system, "writer.desktop", "Writer", "text/plain;");
        entry(&system, "player.desktop", "Player", "audio/mpeg;");
        let file = root.join("my notes");
        std::fs::write(&file, "some words\n").expect("a file");
        let found = programs_among(&places, &[], &file);
        let names: Vec<&str> = found.iter().map(|one| one.name.as_str()).collect();
        assert_eq!(names, ["Writer"]);
        let how = opened_among(&places, &[], &found[0].id, &file).expect("a way");
        assert_eq!(how.commands.len(), 1);
        assert_eq!(how.commands[0][0], "/bin/true");
        assert!(how.commands[0][1].starts_with("file://"), "{how:?}");
        assert!(how.commands[0][1].ends_with("/my%20notes"), "{how:?}");
        assert!(!how.terminal);
        assert!(opened_among(&places, &[], "gone.desktop", &file).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_chosen_browser_is_the_default_and_can_be_taken_back() {
        let root = root();
        let mut places = Places::under(&root);
        places.desktops = vec!["gevrek".into()];
        let system = places.data_dirs[0].join("applications");
        entry(
            &system,
            "firefox.desktop",
            "Firefox",
            "x-scheme-handler/https;",
        );
        entry(
            &system,
            "chrome.desktop",
            "Chrome",
            "x-scheme-handler/https;",
        );
        std::fs::write(
            system.join("mimeapps.list"),
            "[Default Applications]\nx-scheme-handler/https=firefox.desktop;\n",
        )
        .expect("the system's list");
        // The desktop's own list in the person's folder names Firefox too.
        std::fs::create_dir_all(&places.config_home).expect("config");
        std::fs::write(
            places.config_home.join("gevrek-mimeapps.list"),
            "[Default Applications]\nx-scheme-handler/https=firefox.desktop;\n",
        )
        .expect("the desktop's list");
        let key = "x-scheme-handler/https";
        let table = Table::at(places.clone(), Vec::new());
        assert_eq!(
            table.default_for(key).map(|it| it.id),
            Some("firefox.desktop".into())
        );
        assert!(table.kinds().iter().any(|kind| kind.key == key));

        write_choice(&places, &[key.to_string()], Some("chrome.desktop")).expect("written");
        let table = Table::at(places.clone(), Vec::new());
        assert_eq!(
            table.default_for(key).map(|it| it.id),
            Some("chrome.desktop".into())
        );
        assert!(table.chosen(key));
        let written =
            std::fs::read_to_string(places.config_home.join("mimeapps.list")).expect("the list");
        assert!(written.contains("[Default Applications]\nx-scheme-handler/https=chrome.desktop;"));
        assert!(written.contains("[Added Associations]\nx-scheme-handler/https=chrome.desktop;"));

        write_choice(&places, &[key.to_string()], None).expect("taken back");
        let table = Table::at(places, Vec::new());
        assert_eq!(
            table.default_for(key).map(|it| it.id),
            Some("firefox.desktop".into())
        );
        assert!(!table.chosen(key));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_type_is_described_in_the_persons_language() {
        let root = root();
        let mime = root.join("mime/image");
        std::fs::create_dir_all(&mime).expect("folders");
        std::fs::write(
            mime.join("png.xml"),
            "<mime-type type=\"image/png\">\n  <comment>PNG image</comment>\n  <comment xml:lang=\"tr\">PNG görüntüsü &amp; resmi</comment>\n</mime-type>\n",
        )
        .expect("the type");
        let dirs = vec![root.clone()];
        assert_eq!(
            description_of(&dirs, &[], "image/png").as_deref(),
            Some("PNG image")
        );
        assert_eq!(
            description_of(&dirs, &["tr".into()], "image/png").as_deref(),
            Some("PNG görüntüsü & resmi")
        );
        assert_eq!(description_of(&dirs, &[], "../x"), None);
        let _ = std::fs::remove_dir_all(root);
    }
}
