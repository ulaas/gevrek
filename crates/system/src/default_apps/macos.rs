//! The defaults on macOS, through LaunchServices.
//!
//! A key with a dot is a uniform type (`public.html`), one without a
//! scheme of addresses (`https`). A program is known by its bundle
//! (`com.google.Chrome`). Setting the web browser, macOS asks the person
//! to confirm, in a dialog of its own.
//!
//! macOS keeps no list of every type that could be read: the kinds are
//! those of the roles, and whatever is typed on the page.

use super::{Chosen, Handler, Kind};
use crate::macos_cf::{items, string_of, CFTypeRef, Cf};
use std::cell::RefCell;
use std::collections::HashMap;

/// Every role (`kLSRolesAll`).
const ALL_ROLES: u32 = 0xFFFF_FFFF;
const POSIX_PATH_STYLE: isize = 0;

#[link(name = "CoreServices", kind = "framework")]
extern "C" {
    fn LSCopyDefaultHandlerForURLScheme(scheme: CFTypeRef) -> CFTypeRef;
    fn LSCopyAllHandlersForURLScheme(scheme: CFTypeRef) -> CFTypeRef;
    fn LSSetDefaultHandlerForURLScheme(scheme: CFTypeRef, bundle: CFTypeRef) -> i32;
    fn LSCopyDefaultRoleHandlerForContentType(kind: CFTypeRef, role: u32) -> CFTypeRef;
    fn LSCopyAllRoleHandlersForContentType(kind: CFTypeRef, role: u32) -> CFTypeRef;
    fn LSSetDefaultRoleHandlerForContentType(kind: CFTypeRef, role: u32, bundle: CFTypeRef) -> i32;
    fn LSCopyApplicationURLsForBundleIdentifier(
        bundle: CFTypeRef,
        error: *mut CFTypeRef,
    ) -> CFTypeRef;
    fn UTTypeCopyDescription(kind: CFTypeRef) -> CFTypeRef;
    fn UTTypeCopyPreferredTagWithClass(kind: CFTypeRef, class: CFTypeRef) -> CFTypeRef;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFURLCopyFileSystemPath(url: CFTypeRef, style: isize) -> CFTypeRef;
}

fn is_scheme(key: &str) -> bool {
    !key.contains('.')
}

/// What a bundle is called: the name of its application's folder.
fn handler(bundle: &str) -> Handler {
    let id = Cf::string(bundle);
    // SAFETY: the bundle's name is a valid string; what is copied is owned.
    let name = unsafe {
        Cf::owned(LSCopyApplicationURLsForBundleIdentifier(
            id.as_ptr(),
            std::ptr::null_mut(),
        ))
        .and_then(|urls| items(urls.as_ptr()).into_iter().next())
        .and_then(|url| Cf::owned(CFURLCopyFileSystemPath(url.as_ptr(), POSIX_PATH_STYLE)))
        .and_then(|path| string_of(path.as_ptr()))
    }
    .and_then(|path| {
        std::path::Path::new(&path)
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
    });
    Handler {
        id: bundle.to_string(),
        name: name.unwrap_or_else(|| bundle.to_string()),
    }
}

/// What is known of the defaults now.
pub struct Table {
    kinds: Vec<Kind>,
    defaults: RefCell<HashMap<String, Option<Handler>>>,
}

impl Table {
    pub fn load() -> Self {
        let mut kinds: Vec<Kind> = Vec::new();
        for role in super::roles() {
            for key in role.keys {
                if !kinds.iter().any(|kind| kind.key == *key) {
                    kinds.push(kind_of(key));
                }
            }
        }
        kinds.sort_by(|a, b| a.key.cmp(&b.key));
        log::debug!("default applications: {} kinds known", kinds.len());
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
            .find(|kind| kind.key == key)
            .cloned()
            .unwrap_or_else(|| kind_of(key))
    }

    pub fn default_for(&self, key: &str) -> Option<Handler> {
        if let Some(known) = self.defaults.borrow().get(key) {
            return known.clone();
        }
        let name = Cf::string(key);
        // SAFETY: the key is a valid string; what is copied is owned.
        let bundle = unsafe {
            Cf::owned(if is_scheme(key) {
                LSCopyDefaultHandlerForURLScheme(name.as_ptr())
            } else {
                LSCopyDefaultRoleHandlerForContentType(name.as_ptr(), ALL_ROLES)
            })
            .and_then(|bundle| string_of(bundle.as_ptr()))
        };
        let found = bundle.map(|bundle| handler(&bundle));
        self.defaults
            .borrow_mut()
            .insert(key.to_string(), found.clone());
        found
    }

    pub fn candidates(&self, key: &str) -> Vec<Handler> {
        let name = Cf::string(key);
        // SAFETY: the key is a valid string; what is copied is owned.
        let bundles: Vec<String> = unsafe {
            Cf::owned(if is_scheme(key) {
                LSCopyAllHandlersForURLScheme(name.as_ptr())
            } else {
                LSCopyAllRoleHandlersForContentType(name.as_ptr(), ALL_ROLES)
            })
            .map(|list| {
                items(list.as_ptr())
                    .iter()
                    .filter_map(|bundle| string_of(bundle.as_ptr()))
                    .collect()
            })
            .unwrap_or_default()
        };
        let mut found: Vec<Handler> = Vec::new();
        if let Some(default) = self.default_for(key) {
            found.push(default);
        }
        for bundle in bundles {
            if !found
                .iter()
                .any(|known| known.id.eq_ignore_ascii_case(&bundle))
            {
                found.push(handler(&bundle));
            }
        }
        found
    }

    /// macOS does not say whether a default was chosen by the person.
    pub fn chosen(&self, _key: &str) -> bool {
        false
    }
}

fn kind_of(key: &str) -> Kind {
    if is_scheme(key) {
        return Kind {
            key: key.to_string(),
            description: format!("{key}: addresses"),
            endings: Vec::new(),
        };
    }
    let name = Cf::string(key);
    let extension_class = Cf::string("public.filename-extension");
    // SAFETY: valid strings; what is copied is owned.
    let (description, ending) = unsafe {
        (
            Cf::owned(UTTypeCopyDescription(name.as_ptr()))
                .and_then(|text| string_of(text.as_ptr())),
            Cf::owned(UTTypeCopyPreferredTagWithClass(
                name.as_ptr(),
                extension_class.as_ptr(),
            ))
            .and_then(|text| string_of(text.as_ptr())),
        )
    };
    Kind {
        key: key.to_string(),
        description: description.unwrap_or_default(),
        endings: ending
            .map(|ending| vec![format!("*.{ending}")])
            .unwrap_or_default(),
    }
}

/// Make the program the default for the kinds.
pub fn choose(keys: &[String], handler: Option<&Handler>) -> std::io::Result<Chosen> {
    let handler = handler.ok_or_else(|| std::io::Error::other("no program was picked"))?;
    let bundle = Cf::string(&handler.id);
    for key in keys {
        let name = Cf::string(key);
        // SAFETY: valid strings for the call.
        let status = unsafe {
            if is_scheme(key) {
                LSSetDefaultHandlerForURLScheme(name.as_ptr(), bundle.as_ptr())
            } else {
                LSSetDefaultRoleHandlerForContentType(name.as_ptr(), ALL_ROLES, bundle.as_ptr())
            }
        };
        if status != 0 {
            log::debug!(
                "default applications: {} for {key} was refused ({status})",
                handler.id
            );
            return Err(std::io::Error::other(format!(
                "macOS did not set {} for {key} (status {status})",
                handler.name
            )));
        }
    }
    log::debug!("default applications: {} opens {keys:?} now", handler.id);
    Ok(Chosen::Set)
}

/// macOS keeps no choice that could be taken back.
pub fn reset(_keys: &[String]) -> std::io::Result<()> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "macOS keeps no choice to take back: choose another program",
    ))
}
