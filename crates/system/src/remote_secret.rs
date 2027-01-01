//! The remote desktop's secrets: its password, and the key of its
//! certificate. Kept beside gevrek's state, never in the configuration.
//!
//! On Windows each is given to the system to lock (DPAPI): the file can be
//! opened by this user on this machine and is noise to anybody else, also
//! in a backup. On other systems the file is the user's alone to read.
//!
//! The studio sets the password, `gevrek-remote` reads it at each sign-in.

use std::io;
use std::path::PathBuf;

/// The fewest letters a password has. (Eight are all that count for a
/// viewer that cannot encrypt, so fewer would be fewer than there is room
/// for.)
pub const SHORTEST: usize = 8;
/// The most: what viewers let a person type, and more than enough.
pub const LONGEST: usize = 128;

const PASSWORD: &str = "password";

fn folder() -> PathBuf {
    gevrek_model::paths::state_dir().join("remote")
}

fn file(name: &str) -> PathBuf {
    folder().join(name)
}

/// Keep `secret` by `name`, in place of what was kept by it.
pub fn keep(name: &str, secret: &[u8]) -> io::Result<()> {
    std::fs::create_dir_all(folder())?;
    let locked = lock(secret)?;
    // Written beside it and put in its place, so that whoever reads finds
    // the old one or the new one, never half of one.
    let new = file(&format!("{name}.{}.new", std::process::id()));
    write_own(&new, &locked)?;
    std::fs::rename(&new, file(name)).inspect_err(|_| {
        let _ = std::fs::remove_file(&new);
    })
}

/// What is kept by `name`. `None`: nothing, or nothing this user can open.
pub fn kept(name: &str) -> Option<Vec<u8>> {
    unlock(&std::fs::read(file(name)).ok()?)
        .inspect_err(|error| log::warn!("the remote desktop's {name} cannot be opened: {error}"))
        .ok()
}

/// When what is kept by `name` was last changed.
pub fn kept_at(name: &str) -> Option<std::time::SystemTime> {
    std::fs::metadata(file(name)).ok()?.modified().ok()
}

/// Have what is kept by `name` to oneself for as long as what is returned is
/// there, among all that ask so.
pub(crate) fn hold(name: &str) -> io::Result<std::fs::File> {
    std::fs::create_dir_all(folder())?;
    let held = std::fs::File::create(file(&format!("{name}.lock")))?;
    held.lock()?;
    Ok(held)
}

/// The names that something is kept by and that begin so, without that.
pub fn kept_names(beginning: &str) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| !name.ends_with(".new"))
        .filter_map(|name| name.strip_prefix(beginning).map(str::to_string))
        .collect();
    names.sort_unstable();
    names
}

/// Forget what is kept by `name`.
pub fn forget(name: &str) -> io::Result<()> {
    std::fs::remove_file(file(name))
}

/// Why a password is refused, as a sentence.
pub fn refused(password: &str) -> Option<String> {
    let length = password.chars().count();
    if length < SHORTEST {
        return Some(format!("At least {SHORTEST} letters."));
    }
    if password.len() > LONGEST {
        return Some(format!("At most {LONGEST} letters."));
    }
    // (VNC sends it as bytes, and viewers do not agree on which for
    // letters beyond these.)
    if !password.chars().all(|letter| (' '..='~').contains(&letter)) {
        return Some(
            "Only plain letters, digits and signs: viewers send others differently.".into(),
        );
    }
    None
}

/// A password nobody has had: letters that are not taken for one another,
/// and no signs a keyboard hides.
pub fn made_up() -> io::Result<String> {
    // (32 of them: each random byte is as likely to be any.)
    const LETTERS: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|error| io::Error::other(error.to_string()))?;
    Ok(bytes
        .iter()
        .map(|byte| char::from(LETTERS[usize::from(byte % 32)]))
        .collect())
}

pub fn set_password(password: &str) -> io::Result<()> {
    if let Some(why) = refused(password) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, why));
    }
    keep(PASSWORD, password.as_bytes())
}

pub fn password() -> Option<String> {
    String::from_utf8(kept(PASSWORD)?)
        .ok()
        .filter(|password| refused(password).is_none())
}

/// Forget the password: nothing listens without one.
pub fn forget_password() -> io::Result<()> {
    match std::fs::remove_file(file(PASSWORD)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// When the password was last set; `None` where there is none. (Cheap: to
/// be asked again and again.)
pub fn password_set_at() -> Option<std::time::SystemTime> {
    kept_at(PASSWORD)
}

#[cfg(unix)]
pub(crate) fn write_own(path: &std::path::Path, bytes: &[u8]) -> io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?
        .write_all(bytes)
}

#[cfg(not(unix))]
pub(crate) fn write_own(path: &std::path::Path, bytes: &[u8]) -> io::Result<()> {
    std::fs::write(path, bytes)
}

#[cfg(not(windows))]
pub(crate) fn lock(secret: &[u8]) -> io::Result<Vec<u8>> {
    Ok(secret.to_vec())
}

#[cfg(not(windows))]
pub(crate) fn unlock(locked: &[u8]) -> io::Result<Vec<u8>> {
    Ok(locked.to_vec())
}

#[cfg(windows)]
pub(crate) fn lock(secret: &[u8]) -> io::Result<Vec<u8>> {
    dpapi::run(secret, true)
}

#[cfg(windows)]
pub(crate) fn unlock(locked: &[u8]) -> io::Result<Vec<u8>> {
    dpapi::run(locked, false)
}

#[cfg(windows)]
mod dpapi {
    use std::io;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    pub fn run(bytes: &[u8], lock: bool) -> io::Result<Vec<u8>> {
        let given = CRYPT_INTEGER_BLOB {
            cbData: u32::try_from(bytes.len()).map_err(io::Error::other)?,
            pbData: bytes.as_ptr().cast_mut(),
        };
        let mut made = CRYPT_INTEGER_BLOB::default();
        // SAFETY: `given` names bytes that live through the call and are only
        // read; `made` is filled by the system, copied, and given back to it.
        unsafe {
            if lock {
                CryptProtectData(
                    &given,
                    PCWSTR::null(),
                    None,
                    None,
                    None,
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut made,
                )
            } else {
                CryptUnprotectData(
                    &given,
                    None,
                    None,
                    None,
                    None,
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut made,
                )
            }
            .map_err(io::Error::other)?;
            let copy = std::slice::from_raw_parts(made.pbData, made.cbData as usize).to_vec();
            LocalFree(Some(HLOCAL(made.pbData.cast())));
            Ok(copy)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_password_made_up_is_one_and_another_each_time() {
        let (one, other) = (made_up().unwrap(), made_up().unwrap());
        assert_eq!((one.len(), refused(&one)), (16, None));
        assert_ne!(one, other);
    }

    #[test]
    fn a_secret_is_kept_and_not_in_the_clear() {
        keep("a-test", b"correct horse battery").unwrap();
        assert_eq!(
            kept("a-test").as_deref(),
            Some(&b"correct horse battery"[..])
        );
        #[cfg(windows)]
        {
            let on_disk = std::fs::read(file("a-test")).unwrap();
            assert!(!on_disk.windows(7).any(|part| part == b"correct"));
        }
        std::fs::remove_file(file("a-test")).unwrap();
        assert_eq!(kept("a-test"), None);
    }

    #[test]
    fn a_password_that_is_weak_or_would_not_arrive_is_refused() {
        assert!(refused("short").is_some());
        assert!(refused("şifrem12345").is_some());
        assert!(refused(&"x".repeat(LONGEST + 1)).is_some());
        assert!(refused("eight ch").is_none());
        assert!(set_password("short").is_err());
    }
}
