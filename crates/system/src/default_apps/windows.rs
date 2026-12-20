//! The defaults on Windows.
//!
//! Read from the shell: the program an ending or a protocol opens with
//! (`AssocQueryStringW`), the programs that can (`SHAssocEnumHandlers`),
//! and the kinds there are, from the classes of the registry (an ending,
//! or a protocol: a class with a `URL Protocol` value).
//!
//! **Set by the person, not by gevrek.** Since Windows 8 the choice is
//! kept under `UserChoice` with a hash that only Windows makes, so that
//! no program can make itself the default; a choice written there by
//! anyone else is thrown away. So [`choose`] opens Windows' own chooser:
//! "How do you want to open .png files?" for one ending, and the default
//! apps of the Settings for a protocol or a role, where the browser,
//! the mail program and the rest are chosen.

use super::{Chosen, Handler, Kind};
use std::cell::RefCell;
use std::collections::HashMap;
use windows::core::{HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_NO_MORE_ITEMS, ERROR_SUCCESS, HWND};
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Registry::{
    RegEnumKeyExW, RegGetValueW, HKEY_CLASSES_ROOT, RRF_RT_ANY,
};
use windows::Win32::UI::Shell::{
    AssocQueryStringW, IAssocHandler, IEnumAssocHandlers, SHAssocEnumHandlers,
    SHAssocEnumHandlersForProtocolByApplication, SHOpenWithDialog, ShellExecuteW, ASSOCF,
    ASSOCF_INIT_IGNOREUNKNOWN, ASSOCF_IS_PROTOCOL, ASSOCSTR, ASSOCSTR_EXECUTABLE,
    ASSOCSTR_FRIENDLYAPPNAME, ASSOCSTR_FRIENDLYDOCNAME, ASSOC_FILTER_RECOMMENDED,
    OAIF_ALLOW_REGISTRATION, OAIF_FORCE_REGISTRATION, OAIF_REGISTER_EXT, OPENASINFO,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// What is known of the defaults now.
pub struct Table {
    kinds: Vec<Kind>,
    defaults: RefCell<HashMap<String, Option<Handler>>>,
}

fn is_protocol(key: &str) -> bool {
    !key.starts_with('.')
}

/// What the shell says of a kind, where it says something.
fn assoc(key: &str, what: ASSOCSTR) -> Option<String> {
    let mut flags: ASSOCF = ASSOCF_INIT_IGNOREUNKNOWN;
    if is_protocol(key) {
        flags |= ASSOCF_IS_PROTOCOL;
    }
    let key = HSTRING::from(key);
    let mut buffer = vec![0u16; 1024];
    let mut length = buffer.len() as u32;
    // SAFETY: the buffer is as long as `length` says; the key lives for the call.
    let answered = unsafe {
        AssocQueryStringW(
            flags,
            what,
            &key,
            PCWSTR::null(),
            Some(PWSTR(buffer.as_mut_ptr())),
            &mut length,
        )
    };
    if answered.is_err() {
        return None;
    }
    let end = buffer
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(buffer.len());
    let text = String::from_utf16_lossy(&buffer[..end]);
    (!text.is_empty()).then_some(text)
}

/// The text of a string the shell made, let go of.
fn taken(text: PWSTR) -> String {
    if text.is_null() {
        return String::new();
    }
    // SAFETY: the shell gave a string that ends with a zero; it is read
    // once and given back to the allocator it came from.
    unsafe {
        let read = text.to_string().unwrap_or_default();
        CoTaskMemFree(Some(text.0 as *const _));
        read
    }
}

impl Table {
    /// Read the classes of the registry. Many hundreds of keys: best on
    /// a thread of its own.
    pub fn load() -> Self {
        let mut kinds = Vec::new();
        let mut name = vec![0u16; 512];
        for index in 0u32.. {
            let mut length = name.len() as u32;
            // SAFETY: the buffer is as long as `length` says; nothing else is asked.
            let answer = unsafe {
                RegEnumKeyExW(
                    HKEY_CLASSES_ROOT,
                    index,
                    Some(PWSTR(name.as_mut_ptr())),
                    &mut length,
                    None,
                    Some(PWSTR::null()),
                    None,
                    None,
                )
            };
            if answer == ERROR_NO_MORE_ITEMS {
                break;
            }
            if answer != ERROR_SUCCESS {
                continue;
            }
            let key = String::from_utf16_lossy(&name[..length as usize]);
            let wanted = if key.starts_with('.') {
                key.len() > 1
            } else {
                let class = HSTRING::from(key.as_str());
                // SAFETY: only whether the value is there is asked.
                let found = unsafe {
                    RegGetValueW(
                        HKEY_CLASSES_ROOT,
                        &class,
                        windows::core::w!("URL Protocol"),
                        RRF_RT_ANY,
                        None,
                        None,
                        None,
                    )
                };
                found == ERROR_SUCCESS
            };
            // Only what something opens: the rest has nothing to choose.
            if wanted && assoc(&key, ASSOCSTR_EXECUTABLE).is_some() {
                kinds.push(kind_of(&key));
            }
        }
        for role in super::roles() {
            for key in role.keys {
                if !kinds
                    .iter()
                    .any(|kind: &Kind| kind.key.eq_ignore_ascii_case(key))
                {
                    kinds.push(kind_of(key));
                }
            }
        }
        kinds.sort_by_key(|kind| kind.key.to_lowercase());
        log::debug!(
            "default applications: {} kinds read from the registry",
            kinds.len()
        );
        Self {
            kinds,
            defaults: RefCell::new(HashMap::new()),
        }
    }

    pub fn kinds(&self) -> &[Kind] {
        &self.kinds
    }

    pub fn kind(&self, key: &str) -> Kind {
        self.kinds
            .iter()
            .find(|kind| kind.key.eq_ignore_ascii_case(key))
            .cloned()
            .unwrap_or_else(|| kind_of(key))
    }

    pub fn default_for(&self, key: &str) -> Option<Handler> {
        if let Some(known) = self.defaults.borrow().get(key) {
            return known.clone();
        }
        let found = assoc(key, ASSOCSTR_EXECUTABLE).map(|id| Handler {
            name: assoc(key, ASSOCSTR_FRIENDLYAPPNAME).unwrap_or_else(|| id.clone()),
            id,
        });
        self.defaults
            .borrow_mut()
            .insert(key.to_string(), found.clone());
        found
    }

    /// The programs Windows recommends for a kind, the default first.
    pub fn candidates(&self, key: &str) -> Vec<Handler> {
        // (The shell's objects want COM on this thread; where it was
        // started already, in whatever way, this changes nothing.)
        // SAFETY: no pointer is passed.
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let wide = HSTRING::from(key);
        // SAFETY: the key lives for the call; what is given back is owned.
        let list: windows::core::Result<IEnumAssocHandlers> = unsafe {
            if is_protocol(key) {
                SHAssocEnumHandlersForProtocolByApplication(&wide)
            } else {
                SHAssocEnumHandlers(&wide, ASSOC_FILTER_RECOMMENDED)
            }
        };
        let list = match list {
            Ok(list) => list,
            Err(error) => {
                log::debug!("default applications: no programs listed for {key}: {error}");
                return Vec::new();
            }
        };
        let mut found: Vec<Handler> = Vec::new();
        loop {
            let mut one: [Option<IAssocHandler>; 1] = [None];
            let mut fetched = 0u32;
            // SAFETY: room for one, and the count to say whether it came.
            if unsafe { list.Next(&mut one, Some(&mut fetched)) }.is_err() || fetched == 0 {
                break;
            }
            let Some(handler) = one[0].take() else { break };
            // SAFETY: the handler is valid; each string is taken over.
            let (id, name) = unsafe {
                (
                    handler.GetName().map(taken).unwrap_or_default(),
                    handler.GetUIName().map(taken).unwrap_or_default(),
                )
            };
            if !id.is_empty() && !found.iter().any(|known| known.id.eq_ignore_ascii_case(&id)) {
                found.push(Handler {
                    name: if name.is_empty() { id.clone() } else { name },
                    id,
                });
            }
        }
        if let Some(default) = self.default_for(key) {
            if let Some(at) = found
                .iter()
                .position(|handler| handler.id.eq_ignore_ascii_case(&default.id))
            {
                let first = found.remove(at);
                found.insert(0, first);
            }
        }
        found
    }

    /// Windows does not say whether a default was chosen by the person.
    pub fn chosen(&self, _key: &str) -> bool {
        false
    }
}

fn kind_of(key: &str) -> Kind {
    let description = assoc(key, ASSOCSTR_FRIENDLYDOCNAME).unwrap_or_else(|| {
        if is_protocol(key) {
            format!("{key}: addresses")
        } else {
            String::new()
        }
    });
    Kind {
        key: key.to_string(),
        description,
        endings: if is_protocol(key) {
            Vec::new()
        } else {
            vec![format!("*{key}")]
        },
    }
}

/// Open Windows' own chooser for the kinds (the program picked in gevrek
/// cannot be set by it; see the top of this file). It is shown on a
/// thread of its own: the dialog waits until the person closes it.
pub fn choose(keys: &[String], _handler: Option<&Handler>) -> std::io::Result<Chosen> {
    let single_ending = match keys {
        [key] if !is_protocol(key) => Some(key.clone()),
        _ => None,
    };
    std::thread::Builder::new()
        .name("gevrek-open-with".to_string())
        .spawn(move || match single_ending {
            Some(ending) => {
                // SAFETY: no pointer is passed.
                let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
                // (A name of a file of the kind: the file need not be there.)
                let file = HSTRING::from(format!("gevrek{ending}"));
                let info = OPENASINFO {
                    pcszFile: PCWSTR(file.as_ptr()),
                    pcszClass: PCWSTR::null(),
                    oaifInFlags: OAIF_ALLOW_REGISTRATION | OAIF_REGISTER_EXT | OAIF_FORCE_REGISTRATION,
                };
                log::debug!("default applications: Windows' chooser is opened for {ending}");
                // SAFETY: `info` and the name it points to live for the call.
                if let Err(error) = unsafe { SHOpenWithDialog(Some(HWND::default()), &info) } {
                    log::debug!("default applications: the chooser for {ending}: {error}; the Settings instead");
                    open_settings();
                }
            }
            None => open_settings(),
        })?;
    Ok(Chosen::Asked)
}

/// The default apps of the Settings.
fn open_settings() {
    log::debug!("default applications: the Settings' default apps are opened");
    // SAFETY: the strings live for the call; no window is named.
    let opened = unsafe {
        ShellExecuteW(
            Some(HWND::default()),
            windows::core::w!("open"),
            windows::core::w!("ms-settings:defaultapps"),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if (opened.0 as isize) <= 32 {
        log::debug!(
            "default applications: the Settings did not open ({})",
            opened.0 as isize
        );
    }
}

/// Windows keeps no choice gevrek could take back.
pub fn reset(_keys: &[String]) -> std::io::Result<()> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "Windows keeps the choice itself: choose another in its Settings",
    ))
}
