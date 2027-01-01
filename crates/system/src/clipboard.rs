//! What was copied lately, for the launcher to offer again (after a `:`).
//!
//! On Windows the system keeps what is on the clipboard after its program
//! has gone, and has a history of its own (Win+V) for whoever switched it
//! on. gevrek's shell keeps the texts itself, so that its launcher can list
//! them like everything else it lists: it is told each time the clipboard
//! changes, reads the text, and remembers the last thirty. What a password
//! manager marks as not to be kept is not kept. The texts are known after a
//! restart too (unless `copies_saved` says no): in a file only the person's
//! own account can read, on Windows encrypted with it.
//!
//! On macOS the pasteboard's count of changes is looked at twice a second
//! (macOS tells no program when the pasteboard changes); what a password
//! manager marks as concealed or transient (the `org.nspasteboard` types
//! macOS's programs agree on) is not kept.
//!
//! On Linux the shell keeps the clipboard through the compositor
//! (`gevrek-shell`'s own `clipboard`), which this does not replace.

use std::sync::{Arc, Mutex};

/// How many texts are remembered, and how long one may be (in bytes).
pub const REMEMBERED: usize = 30;
pub const LONGEST: usize = 100_000;

/// What a person says of what is remembered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rules {
    pub remembered: usize,
    /// A text with one of these in it is not remembered.
    pub not: Vec<String>,
    /// What looks like a key or a token is remembered as well.
    pub secrets: bool,
    /// Nothing is remembered that was copied in one of these programs (the
    /// names of their files, without the ending; on Linux what the program
    /// calls itself). Not on macOS.
    pub not_from: Vec<String>,
    /// The texts are known after a restart too.
    pub saved: bool,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            remembered: REMEMBERED,
            not: Vec::new(),
            secrets: false,
            not_from: Vec::new(),
            saved: true,
        }
    }
}

/// The program in use, where the shell is told of it (on Linux, where what
/// is copied does not say by whom).
static IN_USE: Mutex<String> = Mutex::new(String::new());

/// This program is in use now: what it calls itself.
pub fn set_in_use(program: &str) {
    let mut known = IN_USE.lock().unwrap_or_else(|error| error.into_inner());
    if *known != program {
        known.clear();
        known.push_str(program);
    }
}

pub fn in_use() -> String {
    let known = IN_USE.lock().unwrap_or_else(|error| error.into_inner());
    known.clone()
}

static RULES: Mutex<Option<Rules>> = Mutex::new(None);

/// By these from now on.
pub fn set_rules(rules: Rules) {
    if !rules.saved {
        // (What was saved before that was wanted no longer goes as well.)
        let _ = std::fs::remove_file(saved_file());
    }
    *RULES
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(rules);
}

pub fn rules() -> Rules {
    let rules = RULES
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    rules.clone().unwrap_or_default()
}

/// Where the texts are kept over a restart.
fn saved_file() -> std::path::PathBuf {
    gevrek_model::paths::state_dir().join("copied-texts")
}

/// Keep the texts for the next start, where that is wanted.
#[cfg(any(windows, target_os = "macos"))]
fn save(texts: &[String]) {
    if !rules().saved {
        return;
    }
    let file = saved_file();
    let written = serde_json::to_vec(texts)
        .map_err(std::io::Error::other)
        .and_then(|text| crate::remote_secret::lock(&text))
        .and_then(|locked| {
            if let Some(folder) = file.parent() {
                std::fs::create_dir_all(folder)?;
            }
            // (Beside it and then in its place: whole, or as it was.)
            let new = file.with_extension("new");
            crate::remote_secret::write_own(&new, &locked)?;
            std::fs::rename(&new, &file)
        });
    if let Err(error) = written {
        log::warn!("what was copied is not kept for the next start: {error}");
    }
}

/// The texts of the last time, those that would be remembered today.
#[cfg(any(windows, target_os = "macos"))]
fn saved() -> Vec<String> {
    let known: Vec<String> = std::fs::read(saved_file())
        .and_then(|locked| crate::remote_secret::unlock(&locked))
        .ok()
        .and_then(|text| serde_json::from_slice(&text).ok())
        .unwrap_or_default();
    let mut texts = Vec::new();
    for text in known.iter().rev() {
        remember(&mut texts, text);
    }
    texts
}

/// How some texts look (Windows' `HTML Format`, `text/html` on Linux), by
/// the texts: put back with them. The newest first.
static LOOKS: Mutex<Vec<(String, Vec<u8>)>> = Mutex::new(Vec::new());

/// How a text looked where it was copied, where that is known.
pub fn look_of(text: &str) -> Option<Vec<u8>> {
    let looks = LOOKS.lock().unwrap_or_else(|error| error.into_inner());
    let found = looks.iter().find(|(known, _)| known == text);
    found.map(|(_, look)| look.clone())
}

pub fn has_look(text: &str) -> bool {
    let looks = LOOKS.lock().unwrap_or_else(|error| error.into_inner());
    looks.iter().any(|(known, _)| known == text)
}

/// Remember how a text looks, or (nothing given) no longer.
pub fn know_look(text: &str, look: Option<Vec<u8>>) {
    let mut looks = LOOKS.lock().unwrap_or_else(|error| error.into_inner());
    looks.retain(|(known, _)| known != text);
    // (Larger than this, it is a whole page with its pictures.)
    if let Some(look) = look.filter(|look| look.len() <= 1 << 20) {
        looks.insert(0, (text.to_string(), look));
        looks.truncate(REMEMBERED);
    }
}

/// How one text looks is known no longer, or (none named) any.
pub fn forget_look(text: Option<&str>) {
    match text {
        Some(text) => know_look(text, None),
        None => LOOKS
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clear(),
    }
}

impl Rules {
    /// Whether what is copied in a program may be remembered.
    pub fn allow_from(&self, program: &str) -> bool {
        let program = program.to_lowercase();
        // (`org.keepassxc.KeePassXC` is found by its last part as well.)
        let last = program.rsplit('.').next().unwrap_or(&program);
        !self.not_from.iter().any(|name| {
            let name = name.trim().to_lowercase();
            let name = name.trim_end_matches(".exe");
            !name.is_empty() && (name == program || name == last)
        })
    }

    /// Whether a text may be remembered.
    pub fn allow(&self, text: &str) -> bool {
        let lower = text.to_lowercase();
        let named = self.not.iter().map(|word| word.trim().to_lowercase());
        (self.secrets || !looks_secret(text))
            && !named
                .filter(|word| !word.is_empty())
                .any(|word| lower.contains(&word))
    }
}

/// Whether a text is a key or a token, by how the services that give them
/// out begin theirs.
pub fn looks_secret(text: &str) -> bool {
    const BEGIN: &[&str] = &[
        "ghp_",
        "gho_",
        "ghu_",
        "ghs_",
        "github_pat_",
        "glpat-",
        "sk-",
        "sk_live_",
        "rk_live_",
        "xoxb-",
        "xoxp-",
        "xoxa-",
        "AKIA",
        "ASIA",
        "AIza",
        "npm_",
        "pypi-",
        "hf_",
        "dop_v1_",
    ];
    let text = text.trim();
    if text.contains("-----BEGIN") && text.contains("PRIVATE KEY-----") {
        return true;
    }
    text.len() >= 20
        && !text.contains(char::is_whitespace)
        && text.contains(|letter: char| letter.is_ascii_digit())
        && BEGIN.iter().any(|begin| text.starts_with(begin))
}

/// Take a text into the list of what was copied: at the front, once, and
/// only if it is worth it (something other than blanks, not enormous).
pub fn remember(texts: &mut Vec<String>, text: &str) {
    let rules = rules();
    let wanted = !text.trim().is_empty() && text.len() <= LONGEST && rules.allow(text);
    set_newest(if wanted { text } else { "" });
    if !wanted {
        return;
    }
    texts.retain(|known| known != text);
    texts.insert(0, text.to_string());
    texts.truncate(rules.remembered);
}

static NEWEST: Mutex<String> = Mutex::new(String::new());

/// This text was copied last; empty: one that is not remembered.
pub fn set_newest(text: &str) {
    let mut newest = NEWEST.lock().unwrap_or_else(|error| error.into_inner());
    newest.clear();
    newest.push_str(text);
}

/// The text that was copied last; empty where that is not remembered.
pub fn newest() -> String {
    NEWEST
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone()
}

/// The keeper, as the shell holds it.
pub struct Keeper {
    /// The texts that were copied, the newest first.
    pub texts: Arc<Mutex<Vec<String>>>,
    #[cfg(windows)]
    put: windows_keeper::Put,
}

#[cfg(target_os = "macos")]
mod mac_keeper {
    use super::{remember, Keeper};
    use objc2_app_kit::{NSPasteboard, NSPasteboardTypePNG, NSPasteboardTypeString};
    use objc2_foundation::{NSData, NSString};
    use std::sync::{Arc, Mutex};

    /// What password managers put on the pasteboard to say: not to be kept.
    const NOT_KEPT: &[&str] = &[
        "org.nspasteboard.ConcealedType",
        "org.nspasteboard.TransientType",
    ];

    /// How often the pasteboard is looked at.
    const LOOK: std::time::Duration = std::time::Duration::from_millis(500);

    pub fn start() -> Option<Keeper> {
        let texts = Arc::new(Mutex::new(super::saved()));
        let kept = Arc::clone(&texts);
        std::thread::Builder::new()
            .name("gevrek-clipboard".to_string())
            .spawn(move || {
                let board = NSPasteboard::generalPasteboard();
                let mut seen = board.changeCount();
                let mut look = || {
                    let count = board.changeCount();
                    if count == seen {
                        return;
                    }
                    seen = count;
                    let concealed = board.types().is_some_and(|types| {
                        types
                            .iter()
                            .any(|kind| NOT_KEPT.contains(&kind.to_string().as_str()))
                    });
                    if concealed {
                        return;
                    }
                    // SAFETY: the system's constant.
                    let Some(text) = board.stringForType(unsafe { NSPasteboardTypeString }) else {
                        // SAFETY: the system's constant.
                        let png = board.dataForType(unsafe { NSPasteboardTypePNG });
                        if let Some(png) = png {
                            crate::copied_pictures::remember(png.to_vec());
                        }
                        return;
                    };
                    let mut texts = kept.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                    remember(&mut texts, &text.to_string());
                    super::save(&texts);
                };
                loop {
                    std::thread::sleep(LOOK);
                    crate::macos_cf::pooled(&mut look);
                }
            })
            .ok()?;
        Some(Keeper { texts })
    }

    /// Make a picture what is on the pasteboard.
    pub fn put_picture(png: &[u8]) {
        let board = NSPasteboard::generalPasteboard();
        board.clearContents();
        // SAFETY: the system's constant.
        board.setData_forType(Some(&NSData::with_bytes(png)), unsafe {
            NSPasteboardTypePNG
        });
    }

    /// Make `text` what is on the pasteboard.
    pub fn put(text: &str) {
        let board = NSPasteboard::generalPasteboard();
        board.clearContents();
        // SAFETY: the system's constant.
        board.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString });
    }
}

impl Keeper {
    /// The texts as they are now.
    pub fn copied(&self) -> Vec<String> {
        self.texts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// Know one text no longer, or (none named) none at all.
    pub fn forget(&self, text: Option<&str>) {
        self.texts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .retain(|known| text.is_some_and(|text| text != known));
        forget_look(text);
        #[cfg(any(windows, target_os = "macos"))]
        save(&self.copied());
    }

    /// Make a picture (a PNG file's bytes) what is on the clipboard.
    pub fn put_picture(&self, png: Arc<Vec<u8>>) {
        #[cfg(windows)]
        self.put.put(windows_keeper::ToPut::Picture(png));
        #[cfg(target_os = "macos")]
        mac_keeper::put_picture(&png);
        #[cfg(not(any(windows, target_os = "macos")))]
        let _ = png;
    }

    /// Make `text` what is on the clipboard, without how it looked.
    pub fn put_plain(&self, text: &str) {
        #[cfg(windows)]
        self.put
            .put(windows_keeper::ToPut::Text(text.to_string(), None));
        #[cfg(not(windows))]
        self.put(text);
    }

    /// Make `text` what is on the clipboard, as it looked where it was
    /// copied.
    pub fn put(&self, text: &str) {
        #[cfg(windows)]
        self.put
            .put(windows_keeper::ToPut::Text(text.to_string(), look_of(text)));
        #[cfg(target_os = "macos")]
        mac_keeper::put(text);
        #[cfg(not(any(windows, target_os = "macos")))]
        let _ = text;
    }
}

/// Start keeping what is copied. `None` where this does not (anywhere but
/// Windows), or when the system cannot be listened to.
pub fn start() -> Option<Keeper> {
    #[cfg(windows)]
    {
        windows_keeper::start()
    }
    #[cfg(target_os = "macos")]
    {
        mac_keeper::start()
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        None
    }
}

#[cfg(windows)]
mod windows_keeper {
    use super::{remember, Keeper};
    use std::sync::{mpsc, Arc, Mutex};
    use windows::core::w;
    use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::DataExchange::{
        AddClipboardFormatListener, CloseClipboard, EmptyClipboard, GetClipboardData,
        GetClipboardOwner, IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW,
        SetClipboardData,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Memory::{
        GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetForegroundWindow, GetMessageW,
        GetWindowThreadProcessId, PostMessageW, RegisterClassExW, HWND_MESSAGE, MSG,
        WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WNDCLASSEXW,
    };

    /// Text, in the system's wide letters (`CF_UNICODETEXT`).
    const TEXT: u32 = 13;
    /// A picture as Windows' programs have them (`CF_DIB`).
    const BITMAP: u32 = 8;
    /// More than this is not taken in at once.
    const MOST: usize = 128 << 20;
    const WM_CLIPBOARDUPDATE: u32 = 0x031D;
    /// "There is a text to put on the clipboard."
    const PUT: u32 = WM_APP + 1;

    /// How the shell asks for a text to be put on the clipboard.
    pub struct Put {
        things: mpsc::Sender<ToPut>,
        window: isize,
    }

    pub enum ToPut {
        /// A text, and how it looks where that is known.
        Text(String, Option<Vec<u8>>),
        /// A PNG file's bytes.
        Picture(Arc<Vec<u8>>),
    }

    impl Put {
        pub fn put(&self, thing: ToPut) {
            if self.things.send(thing).is_ok() {
                // SAFETY: a message to the keeper's own window.
                let _ = unsafe {
                    PostMessageW(Some(HWND(self.window as *mut _)), PUT, WPARAM(0), LPARAM(0))
                };
            }
        }
    }

    /// # Safety
    /// Called by Windows alone, on the thread that made the window, with the
    /// window and what belongs to the message.
    unsafe extern "system" fn proc(
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        DefWindowProcW(window, message, wparam, lparam)
    }

    pub fn start() -> Option<Keeper> {
        let texts = Arc::new(Mutex::new(super::saved()));
        let kept = Arc::clone(&texts);
        let (put, to_put) = mpsc::channel::<ToPut>();
        let (ready, is_ready) = mpsc::channel::<isize>();
        std::thread::Builder::new()
            .name("gevrek-clipboard".to_string())
            .spawn(move || {
                // SAFETY: a window of this thread's own that is never
                // shown, told when the clipboard changes; its messages are
                // read here for as long as the program runs.
                unsafe {
                    let module = GetModuleHandleW(None).unwrap_or_default();
                    let class = w!("Gevrek_ShellClipboard");
                    RegisterClassExW(&WNDCLASSEXW {
                        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                        lpfnWndProc: Some(proc),
                        hInstance: module.into(),
                        lpszClassName: class,
                        ..Default::default()
                    });
                    let window = CreateWindowExW(
                        WINDOW_EX_STYLE(0),
                        class,
                        class,
                        WINDOW_STYLE(0),
                        0,
                        0,
                        0,
                        0,
                        Some(HWND_MESSAGE),
                        None,
                        Some(module.into()),
                        None,
                    );
                    let Ok(window) = window else {
                        let _ = ready.send(0);
                        return;
                    };
                    if AddClipboardFormatListener(window).is_err() {
                        let _ = ready.send(0);
                        return;
                    }
                    let _ = ready.send(window.0 as isize);
                    // What programs put beside a text that is not to be kept.
                    let secret = RegisterClipboardFormatW(w!(
                        "ExcludeClipboardContentFromMonitorProcessing"
                    ));
                    let html = RegisterClipboardFormatW(w!("HTML Format"));
                    let png = RegisterClipboardFormatW(w!("PNG"));
                    // What this thread put there itself is known already.
                    let mut own: Option<String> = None;
                    let mut message = MSG::default();
                    while GetMessageW(&mut message, None, 0, 0).as_bool() {
                        match message.message {
                            WM_CLIPBOARDUPDATE => {
                                if secret != 0 && IsClipboardFormatAvailable(secret).is_ok() {
                                    continue;
                                }
                                if !super::rules().allow_from(&copied_in()) {
                                    continue;
                                }
                                if let Some(text) = read(window) {
                                    // (Put there by this thread: its look
                                    // is known, or was not wanted.)
                                    if own.take().as_deref() != Some(text.as_str()) {
                                        super::know_look(&text, bytes(window, html));
                                    }
                                    let mut texts = kept
                                        .lock()
                                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                                    let before = texts.first().cloned();
                                    remember(&mut texts, &text);
                                    if texts.first() != before.as_ref() {
                                        super::save(&texts);
                                    }
                                } else {
                                    let picture = bytes(window, png).or_else(|| {
                                        bytes(window, BITMAP).and_then(|bitmap| {
                                            crate::copied_pictures::png_of_bitmap(&bitmap)
                                        })
                                    });
                                    if let Some(picture) = picture {
                                        crate::copied_pictures::remember(picture);
                                    }
                                }
                            }
                            PUT => {
                                while let Ok(thing) = to_put.try_recv() {
                                    match thing {
                                        ToPut::Text(text, look) => {
                                            let mut things = vec![(TEXT, wide(&text))];
                                            things.extend(look.map(|look| (html, look)));
                                            if write(window, &things) {
                                                own = Some(text);
                                            }
                                        }
                                        ToPut::Picture(picture) => {
                                            let mut things = vec![(png, picture.to_vec())];
                                            let bitmap =
                                                crate::copied_pictures::bitmap_of_png(&picture);
                                            things.extend(bitmap.map(|bitmap| (BITMAP, bitmap)));
                                            write(window, &things);
                                        }
                                    }
                                }
                            }
                            _ => {
                                DispatchMessageW(&message);
                            }
                        }
                    }
                }
            })
            .ok()?;
        let window = is_ready.recv().ok().filter(|window| *window != 0)?;
        Some(Keeper {
            texts,
            put: Put {
                things: put,
                window,
            },
        })
    }

    /// The text on the clipboard, if it has one.
    ///
    /// # Safety
    /// `window` is a window of this thread, for which the clipboard is
    /// opened; it is closed again here. What lies there is the system's: read
    /// while it is locked, no further than it reaches, and not kept.
    unsafe fn read(window: HWND) -> Option<String> {
        IsClipboardFormatAvailable(TEXT).ok()?;
        OpenClipboard(Some(window)).ok()?;
        let text = (|| {
            let data = GetClipboardData(TEXT).ok()?;
            let memory = HGLOBAL(data.0);
            let letters = GlobalLock(memory) as *const u16;
            if letters.is_null() {
                return None;
            }
            // No further than the memory goes: a program may put a text
            // there that does not end with a nought. (It was read until
            // one came, wherever that was.)
            let most = GlobalSize(memory) / std::mem::size_of::<u16>();
            let all = std::slice::from_raw_parts(letters, most);
            let length = all.iter().position(|letter| *letter == 0).unwrap_or(most);
            let text = String::from_utf16(&all[..length]).ok();
            let _ = GlobalUnlock(memory);
            text
        })();
        let _ = CloseClipboard();
        text
    }

    /// What lies on the clipboard in one format, as it is.
    ///
    /// # Safety
    /// As with [`read`].
    unsafe fn bytes(window: HWND, format: u32) -> Option<Vec<u8>> {
        if format == 0 {
            return None;
        }
        IsClipboardFormatAvailable(format).ok()?;
        OpenClipboard(Some(window)).ok()?;
        let found = (|| {
            let data = GetClipboardData(format).ok()?;
            let memory = HGLOBAL(data.0);
            let length = GlobalSize(memory);
            if length > MOST {
                return None;
            }
            let from = GlobalLock(memory) as *const u8;
            if from.is_null() {
                return None;
            }
            let copy = std::slice::from_raw_parts(from, length).to_vec();
            let _ = GlobalUnlock(memory);
            Some(copy)
        })();
        let _ = CloseClipboard();
        found
    }

    /// The program that put something on the clipboard, by its file's name
    /// without the ending; the one in front, where nobody says so.
    fn copied_in() -> String {
        let mut process = 0u32;
        // SAFETY: plain questions; the number is ours.
        unsafe {
            let window = GetClipboardOwner().unwrap_or_else(|_| GetForegroundWindow());
            GetWindowThreadProcessId(window, Some(&mut process));
        }
        let path = crate::sound::program_of(process);
        let name = std::path::Path::new(&path).file_stem();
        name.map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    /// A text as the clipboard has it: wide letters, and a nought.
    fn wide(text: &str) -> Vec<u8> {
        let letters = text.encode_utf16().chain(std::iter::once(0));
        letters.flat_map(u16::to_le_bytes).collect()
    }

    /// Put something on the clipboard, in each of these formats. Whether
    /// the system took the first.
    ///
    /// # Safety
    /// `window` is a window of this thread, for which the clipboard is
    /// opened; it is closed again here. The memory made here is the system's
    /// once the clipboard took it, and freed here where it did not.
    unsafe fn write(window: HWND, things: &[(u32, Vec<u8>)]) -> bool {
        if OpenClipboard(Some(window)).is_err() {
            return false;
        }
        let one = |format: u32, bytes: &[u8]| {
            let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1)).ok()?;
            let to = GlobalLock(memory) as *mut u8;
            if to.is_null() {
                let _ = GlobalFree(Some(memory));
                return None;
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), to, bytes.len());
            let _ = GlobalUnlock(memory);
            if SetClipboardData(format, Some(HANDLE(memory.0))).is_err() {
                let _ = GlobalFree(Some(memory));
                return None;
            }
            Some(())
        };
        let mut taken = false;
        if EmptyClipboard().is_ok() {
            for (at, (format, bytes)) in things.iter().enumerate() {
                let took = *format != 0 && one(*format, bytes).is_some();
                taken |= took && at == 0;
            }
        }
        let _ = CloseClipboard();
        taken
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_looks_like_a_key_or_was_named_is_not_remembered() {
        let rules = Rules::default();
        // (Made up here, and put together so that no file has one whole.)
        let token = format!("{}{}", "ghp_", "0123456789abcdefghijABCDEFGHIJ");
        assert!(!rules.allow(&token));
        assert!(!rules.allow("-----BEGIN RSA PRIVATE KEY-----\nabc"));
        assert!(rules.allow("sk-ate park at 10"));
        assert!(rules.allow("a plain text of more than twenty letters 1"));
        let own = Rules {
            not: vec![" Payroll ".to_string(), String::new()],
            secrets: true,
            ..Default::default()
        };
        assert!(own.allow(&token));
        assert!(!own.allow("the payroll of May"));
        assert!(own.allow("anything else"));
    }

    #[test]
    fn what_is_copied_in_a_named_program_is_not_remembered() {
        let rules = Rules {
            not_from: vec![" KeePass.exe".to_string(), String::new()],
            ..Default::default()
        };
        assert!(!rules.allow_from("keepass"));
        assert!(!rules.allow_from("org.example.KeePass"));
        assert!(rules.allow_from("org.keepass.notes"));
        assert!(rules.allow_from("notepad"));
        assert!(rules.allow_from(""));
    }

    #[test]
    fn how_a_text_looked_is_known_until_it_is_copied_without() {
        know_look("a text of this test", Some(b"<b>".to_vec()));
        assert!(has_look("a text of this test"));
        assert_eq!(look_of("a text of this test"), Some(b"<b>".to_vec()));
        know_look("a text of this test", None);
        assert!(!has_look("a text of this test"));
    }

    #[test]
    fn what_was_copied_is_remembered_once_and_the_newest_first() {
        let mut texts = Vec::new();
        remember(&mut texts, "one");
        remember(&mut texts, "two");
        remember(&mut texts, "one");
        assert_eq!(texts, ["one", "two"]);
        // Blanks and what is enormous are not worth keeping.
        remember(&mut texts, "   \n");
        remember(&mut texts, &"x".repeat(LONGEST + 1));
        assert_eq!(texts.len(), 2);
        for number in 0..40 {
            remember(&mut texts, &format!("text {number}"));
        }
        assert_eq!(texts.len(), REMEMBERED);
        assert_eq!(texts[0], "text 39");
    }
}
