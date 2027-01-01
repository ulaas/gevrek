//! Files to and from another machine.

use crate::{line, machines};
use anyhow::Result;
use gevrek_model::remote::FILES_NAME;
use gevrek_remote::files::{self, Line, Went};
use std::path::{Path, PathBuf};

fn to(name: &str) -> Result<Line> {
    let (reader, writer) = line::sign_in(&machines::get(name)?, FILES_NAME)?;
    Line::new(reader, writer)
}

/// How many bytes there are to send. (A link in a folder is not sent.)
pub fn size(path: &Path) -> u64 {
    match std::fs::read_dir(path) {
        Ok(within) => within
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|kind| !kind.is_symlink()))
            .map(|entry| size(&entry.path()))
            .sum(),
        Err(_) => std::fs::metadata(path).map_or(0, |data| data.len()),
    }
}

/// Where they are there.
pub fn send(name: &str, paths: &[PathBuf], went: Went) -> Result<Vec<String>> {
    files::give(&mut to(name)?, paths, went)
}

/// Where it is here.
pub fn get(name: &str, path: &str, into: Option<PathBuf>, went: Went) -> Result<Vec<PathBuf>> {
    let into = match into {
        Some(into) => std::path::absolute(into)?,
        None => files::downloads()?,
    };
    files::fetch(&mut to(name)?, path, &into, went)
}
