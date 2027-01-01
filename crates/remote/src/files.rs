//! Files carried between two machines: on a line of their own, each told of
//! in a line of JSON with its bytes behind it. Whoever takes them puts them
//! where nothing is yet; what came in part goes again.

use crate::line::{Reader, Writer};
use anyhow::{bail, ensure, Context, Result};
use gevrek_model::remote::Carried;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

const LONGEST: u64 = 64 << 10;
/// Longer without a word, and the other side is taken to be gone.
const PATIENCE: Duration = Duration::from_secs(60);

pub struct Line {
    reader: BufReader<Reader>,
    writer: Writer,
}

/// How many bytes have gone over the line.
pub type Went<'a> = &'a mut dyn FnMut(u64);

impl Line {
    pub fn new(reader: Reader, writer: Writer) -> Result<Self> {
        reader.patience(Some(PATIENCE))?;
        Ok(Self {
            reader: BufReader::with_capacity(64 << 10, reader),
            writer,
        })
    }

    pub fn say(&mut self, what: &Carried) -> Result<()> {
        let mut line = serde_json::to_vec(what)?;
        line.push(b'\n');
        Ok(self.writer.send(&line)?)
    }

    pub fn hear(&mut self) -> Result<Carried> {
        let mut line = Vec::new();
        (&mut self.reader)
            .take(LONGEST)
            .read_until(b'\n', &mut line)?;
        ensure!(line.last() == Some(&b'\n'), "the other machine is gone");
        match serde_json::from_slice(&line).context("it says what is not understood")? {
            Carried::Refused { why } => bail!("{why}"),
            said => Ok(said),
        }
    }

    /// Send these files, and folders with what is in them. Where they were
    /// put.
    pub fn send(&mut self, paths: &[PathBuf], went: Went) -> Result<Vec<String>> {
        // (Before anything goes: one that is not there is often misspelt.)
        for path in paths {
            std::fs::metadata(path).with_context(|| not_there(path))?;
        }
        let sent = paths.iter().try_for_each(|path| {
            let path = std::path::absolute(path)?;
            let name = path.file_name().context("A whole drive is not sent")?;
            self.one(&path, &name.to_string_lossy(), 0, went)
        });
        // (Where the other side had enough it says why, and hangs up.)
        let done = sent.and_then(|()| self.say(&Carried::Done));
        if let Err(error) = done {
            let _ = self.reader.get_ref().patience(Some(Duration::from_secs(5)));
            return match self.hear() {
                Err(why) if why.downcast_ref::<std::io::Error>().is_none() => Err(why),
                _ => Err(error),
            };
        }
        match self.hear()? {
            Carried::Taken { places } => Ok(places),
            _ => bail!("it does not say whether the files arrived"),
        }
    }

    fn one(&mut self, path: &Path, name: &str, deep: u32, went: Went) -> Result<()> {
        ensure!(deep < 64, "The folders in {name} go too deep");
        let what = std::fs::metadata(path).with_context(|| not_there(path))?;
        if what.is_dir() {
            self.say(&Carried::Folder { name: name.into() })?;
            let mut within: Vec<_> = std::fs::read_dir(path)
                .with_context(|| not_there(path))?
                .collect::<Result<_, _>>()?;
            within.sort_by_key(std::fs::DirEntry::file_name);
            for entry in within {
                // (A link may lead out of the folder, or round in a circle.)
                if entry.file_type()?.is_symlink() {
                    log::info!("a link is not sent: {}", entry.path().display());
                    continue;
                }
                let name = format!("{name}/{}", entry.file_name().to_string_lossy());
                self.one(&entry.path(), &name, deep + 1, went)?;
            }
            return Ok(());
        }
        ensure!(what.is_file(), "{} is no file", path.display());
        let mut file = File::open(path).with_context(|| not_there(path))?;
        let size = file.metadata()?.len();
        self.say(&Carried::File {
            name: name.into(),
            size,
        })?;
        let mut left = size;
        let mut part = vec![0; 256 << 10];
        while left > 0 {
            let most = part.len().min(usize::try_from(left).unwrap_or(usize::MAX));
            let count = file.read(&mut part[..most])?;
            ensure!(count > 0, "{} got shorter as it was sent", path.display());
            self.writer.send(&part[..count])?;
            left -= count as u64;
            went(count as u64);
        }
        Ok(())
    }

    /// Take what is sent, into this folder. Where it is now.
    pub fn take(&mut self, into: &Path, went: Went) -> Result<Vec<PathBuf>> {
        std::fs::create_dir_all(into)
            .with_context(|| format!("{} cannot be written to", into.display()))?;
        let mut taken = Taken::default();
        loop {
            let (name, size) = match self.hear()? {
                Carried::Done => break,
                Carried::Folder { name } => (name, None),
                Carried::File { name, size } => (name, Some(size)),
                _ => bail!("it says what has no place among files"),
            };
            let place = taken.place(into, &name)?;
            let failed = || format!("{} cannot be written", place.display());
            let Some(size) = size else {
                std::fs::create_dir(&place).with_context(failed)?;
                taken.made(&place, into);
                continue;
            };
            let mut file = File::create_new(&place).with_context(failed)?;
            taken.made(&place, into);
            let mut left = size;
            while left > 0 {
                let came = self.reader.fill_buf()?;
                ensure!(!came.is_empty(), "the other machine is gone");
                let count = came.len().min(usize::try_from(left).unwrap_or(usize::MAX));
                file.write_all(&came[..count]).with_context(failed)?;
                self.reader.consume(count);
                left -= count as u64;
                went(count as u64);
            }
        }
        taken.whole = true;
        Ok(std::mem::take(&mut taken.tops))
    }

    /// Say that it is not done, so that the other side hears it also while
    /// it sends.
    fn refuse(&mut self, why: &str) {
        let refused = Carried::Refused { why: why.into() };
        if self.say(&refused).is_err() {
            return;
        }
        let began = std::time::Instant::now();
        let _ = self.reader.get_ref().patience(Some(Duration::from_secs(5)));
        let mut sink = [0; 64 << 10];
        while began.elapsed() < Duration::from_secs(5)
            && self.reader.read(&mut sink).is_ok_and(|count| count > 0)
        {}
    }
}

fn not_there(path: &Path) -> String {
    format!("{} cannot be read", path.display())
}

/// What was taken: gone again unless it is whole.
#[derive(Default)]
struct Taken {
    tops: Vec<PathBuf>,
    /// The folder that is being filled, by the name it came with.
    folder: Option<(String, PathBuf)>,
    whole: bool,
}

impl Taken {
    /// Where something that came with this name goes: nowhere but in the
    /// folder, whatever the name says.
    fn place(&mut self, into: &Path, name: &str) -> Result<PathBuf> {
        let mut parts = name.split('/');
        let top = parts.next().unwrap_or_default();
        let rest: Vec<&str> = parts.collect();
        if rest.is_empty() {
            let place = free(into, &safe(top)?)?;
            self.folder = Some((top.to_string(), place.clone()));
            return Ok(place);
        }
        let (known, place) = self.folder.as_ref().context("a file without its folder")?;
        ensure!(known == top, "a file without its folder");
        rest.iter()
            .try_fold(place.clone(), |place, part| Ok(place.join(safe(part)?)))
    }

    fn made(&mut self, place: &Path, into: &Path) {
        if place.parent() == Some(into) {
            self.tops.push(place.to_path_buf());
        }
    }
}

impl Drop for Taken {
    fn drop(&mut self) {
        if self.whole {
            return;
        }
        for top in &self.tops {
            // (Each was made here, where nothing was.)
            let _ = if top.is_dir() {
                std::fs::remove_dir_all(top)
            } else {
                std::fs::remove_file(top)
            };
        }
    }
}

/// A file's name as every system takes it.
fn safe(name: &str) -> Result<String> {
    ensure!(
        !matches!(name, "" | "." | ".."),
        "a file's name that is none: {name:?}"
    );
    let name: String = name
        .chars()
        .map(|letter| match letter {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            letter if letter.is_control() => '_',
            letter => letter,
        })
        .collect();
    let name = name.trim_end_matches(['.', ' ']);
    let stem = name.split('.').next().unwrap_or_default().to_uppercase();
    let device = matches!(stem.trim_end(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.ends_with(|digit: char| digit.is_ascii_digit()));
    Ok(if name.is_empty() || device {
        format!("_{name}")
    } else {
        name.to_string()
    })
}

/// `name`, or with a number behind it where there is one already.
fn free(into: &Path, name: &str) -> Result<PathBuf> {
    let (stem, end) = match name.rfind('.') {
        Some(at) if at > 0 => name.split_at(at),
        _ => (name, ""),
    };
    (1..10_000)
        .map(|number| match number {
            1 => into.join(name),
            _ => into.join(format!("{stem} ({number}){end}")),
        })
        .find(|place| std::fs::symlink_metadata(place).is_err())
        .with_context(|| format!("there are too many of {name}"))
}

/// Where files that come are put.
pub fn downloads() -> Result<PathBuf> {
    dirs::download_dir()
        .or_else(|| Some(dirs::home_dir()?.join("Downloads")))
        .context("there is no folder for downloads")
}

/// Do what another machine asks: take its files, or give it some of these.
pub fn serve(reader: Reader, writer: Writer, view_only: bool, into: &Path) -> Result<()> {
    let mut line = Line::new(reader, writer)?;
    if view_only {
        line.refuse("Whoever connects to that machine may only look");
        return Ok(());
    }
    line.say(&Carried::Ready)?;
    let done = match line.hear() {
        // (It asked for nothing and went.)
        Err(_) => return Ok(()),
        Ok(Carried::Want { path }) => match gevrek_model::happening::watched_path(&path) {
            Some(path) => {
                log::info!("{} is sent to another machine", path.display());
                line.send(&[path], &mut |_| {}).map(drop)
            }
            None => Err(anyhow::anyhow!(
                "Say where it is from the root on, or from ~"
            )),
        },
        Ok(Carried::Give) => line.take(into, &mut |_| {}).and_then(|taken| {
            log::info!("{} came from another machine", taken.len());
            let places = taken.iter().map(|one| one.display().to_string()).collect();
            line.say(&Carried::Taken { places })
        }),
        Ok(_) => Err(anyhow::anyhow!("gevrek there is older and cannot do that")),
    };
    if let Err(error) = &done {
        line.refuse(&format!("{error:#}"));
    }
    done
}

/// Give another machine files. Where they are there.
pub fn give(line: &mut Line, paths: &[PathBuf], went: Went) -> Result<Vec<String>> {
    ready(line)?;
    line.say(&Carried::Give)?;
    line.send(paths, went)
}

/// Fetch a file or a folder of another machine. Where it is here.
pub fn fetch(line: &mut Line, path: &str, into: &Path, went: Went) -> Result<Vec<PathBuf>> {
    ready(line)?;
    line.say(&Carried::Want { path: path.into() })?;
    let taken = line.take(into, went)?;
    let places = Vec::new();
    line.say(&Carried::Taken { places })?;
    Ok(taken)
}

fn ready(line: &mut Line) -> Result<()> {
    match line.hear()? {
        Carried::Ready => Ok(()),
        _ => bail!("it says what has no place among files"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::line::halves;
    use std::net::{TcpListener, TcpStream};

    fn folder(name: &str) -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("gevrek-files-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    /// A line to a machine that puts files here.
    fn there(into: &Path, view_only: bool) -> Line {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let socket = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let into = into.to_path_buf();
        std::thread::spawn(move || {
            let (reader, writer) = halves(listener.accept().unwrap().0).unwrap();
            let _ = serve(reader, writer, view_only, &into);
        });
        let (reader, writer) = halves(socket).unwrap();
        Line::new(reader, writer).unwrap()
    }

    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort_unstable();
        names
    }

    #[test]
    fn files_and_folders_arrive_whole_and_take_no_others_place() {
        let (from, to) = (folder("from"), folder("to"));
        let large: Vec<u8> = (0..700_001u32).map(|number| (number * 31) as u8).collect();
        std::fs::write(from.join("large.bin"), &large).unwrap();
        std::fs::write(from.join("empty.txt"), "").unwrap();
        std::fs::create_dir_all(from.join("site/css")).unwrap();
        std::fs::write(from.join("site/css/a.css"), "a {}").unwrap();
        std::fs::write(to.join("large.bin"), "another").unwrap();

        let sent = ["large.bin", "empty.txt", "site"].map(|name| from.join(name));
        let mut went = 0;
        let mut line = there(&to, false);
        let places = give(&mut line, &sent, &mut |count| went += count).unwrap();
        assert_eq!(went, 700_005);
        assert_eq!(places.len(), 3);
        assert_eq!(
            names(&to),
            ["empty.txt", "large (2).bin", "large.bin", "site"]
        );
        assert_eq!(std::fs::read(to.join("large (2).bin")).unwrap(), large);
        assert_eq!(std::fs::read(to.join("large.bin")).unwrap(), b"another");
        assert_eq!(std::fs::read(to.join("site/css/a.css")).unwrap(), b"a {}");

        // And back.
        let back = folder("back");
        let path = to.join("site").display().to_string();
        let came = fetch(&mut there(&to, false), &path, &back, &mut |_| {}).unwrap();
        assert_eq!(came, [back.join("site")]);
        assert_eq!(std::fs::read(back.join("site/css/a.css")).unwrap(), b"a {}");
        for path in [
            "relative.txt".to_string(),
            to.join("none").display().to_string(),
        ] {
            assert!(fetch(&mut there(&to, false), &path, &back, &mut |_| {}).is_err());
        }
        let why = give(&mut there(&to, true), &sent, &mut |_| {}).unwrap_err();
        assert!(why.to_string().contains("only look"), "{why:#}");
        assert!(give(&mut there(&to, false), &[from.join("none")], &mut |_| {}).is_err());
        for folder in [from, to, back] {
            std::fs::remove_dir_all(folder).unwrap();
        }
    }

    #[test]
    fn nothing_is_put_outside_or_left_in_part() {
        let to = folder("outside");
        let into = to.join("in");
        std::fs::create_dir(&into).unwrap();
        let file = |name: &str, size| Carried::File {
            name: name.to_string(),
            size,
        };
        for name in ["../out.txt", "a/../../out.txt", "..", "", "none/file.txt"] {
            let mut line = there(&into, false);
            ready(&mut line).unwrap();
            line.say(&Carried::Give).unwrap();
            line.say(&file(name, 0)).unwrap();
            line.say(&Carried::Done).unwrap();
            assert!(line.hear().is_err(), "{name}");
        }
        // One that ends in the middle.
        let mut line = there(&into, false);
        ready(&mut line).unwrap();
        line.say(&Carried::Give).unwrap();
        line.say(&file("half.txt", 10)).unwrap();
        line.writer.send(b"half").unwrap();
        line.writer.close();
        let began = std::time::Instant::now();
        std::thread::sleep(Duration::from_millis(100));
        while !names(&into).is_empty() {
            assert!(began.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(names(&to), ["in"]);
        std::fs::remove_dir_all(to).unwrap();
    }

    #[test]
    fn a_name_is_one_that_every_system_takes() {
        for (name, is) in [
            ("a b.txt", "a b.txt"),
            (r"C:\x", "C__x"),
            ("what?.", "what_"),
            ("nul.txt", "_nul.txt"),
            ("COM1", "_COM1"),
            ("common", "common"),
            ("...", "_"),
        ] {
            assert_eq!(safe(name).unwrap(), is);
        }
    }
}
