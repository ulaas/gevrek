//! What the windows of other programs can be told to do: the items of their
//! menus, and their tabs (a browser's, the file manager's, the terminal's).
//!
//! Windows only. Menus of the old kind are read and pressed as Windows
//! keeps them; the rest by what programs tell screen readers (UI
//! Automation). The page a browser shows is not looked into.
//!
//! What is in a menu that a program draws itself is there only while the menu
//! is open: [`within`] opens it, reads it and closes it again.

/// Something that can be pressed in a window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Control {
    pub kind: Kind,
    /// The menus on the way to it and its own name, or the tab's title.
    pub path: Vec<String>,
    /// The keys that do the same.
    pub keys: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// An item of a menu as Windows keeps it.
    Menu,
    /// A menu that the program draws itself, by its title alone, or an item
    /// of it.
    Drawn,
    Tab,
}

/// What a menu says of an item: its name without the mark of its letter,
/// and its keys.
#[cfg_attr(not(windows), allow(dead_code))]
fn named(text: &str) -> (String, String) {
    let (name, keys) = text.split_once('\t').unwrap_or((text, ""));
    // (`&File`: the F is underlined; `&&` is the sign itself.)
    let mut plain = String::new();
    let mut letters = name.chars();
    while let Some(letter) = letters.next() {
        match letter {
            '&' => plain.extend(letters.next()),
            other => plain.push(other),
        }
    }
    (plain.trim().to_string(), keys.trim().to_string())
}

#[cfg(windows)]
pub use windows_own::{menu, press, tabs, within};

#[cfg(windows)]
mod windows_own {
    use super::{named, Control, Kind};
    use std::time::{Duration, Instant};
    use windows::core::BOOL;
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_MULTITHREADED,
    };
    use windows::Win32::System::Variant::VARIANT;
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationExpandCollapsePattern,
        IUIAutomationInvokePattern, IUIAutomationSelectionItemPattern, TreeScope_Children,
        TreeScope_Descendants, UIA_ControlTypePropertyId, UIA_DocumentControlTypeId,
        UIA_ExpandCollapsePatternId, UIA_InvokePatternId, UIA_MenuItemControlTypeId,
        UIA_SelectionItemPatternId, UIA_TabItemControlTypeId, UIA_CONTROLTYPE_ID,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetMenu, GetMenuItemCount, GetMenuItemID, GetMenuState, GetMenuStringW,
        GetSubMenu, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, HMENU, MF_BYPOSITION,
        MF_DISABLED, MF_GRAYED, WM_COMMAND,
    };

    /// How many elements of a window are looked at, and how deep.
    const MOST: usize = 1500;
    const DEEPEST: usize = 14;
    /// How long a menu may take to open.
    const OPENS: Duration = Duration::from_millis(800);

    fn window(id: u64) -> HWND {
        HWND(id as isize as *mut _)
    }

    /// Every item under a menu with the number its program knows it by.
    fn items(menu: HMENU, before: &[String], found: &mut Vec<(Control, u32)>) {
        if before.len() > 6 {
            return;
        }
        // SAFETY: a menu that is gone by now answers with nothing; the text
        // is ours, and its length is told.
        unsafe {
            for at in 0..GetMenuItemCount(Some(menu)).max(0) {
                let mut letters = [0u16; 260];
                let length = GetMenuStringW(menu, at as u32, Some(&mut letters), MF_BYPOSITION);
                let text = String::from_utf16_lossy(&letters[..length.max(0) as usize]);
                let (name, keys) = named(&text);
                if name.is_empty() {
                    continue;
                }
                let mut path = before.to_vec();
                path.push(name);
                let under = GetSubMenu(menu, at);
                if !under.is_invalid() {
                    items(under, &path, found);
                    continue;
                }
                let state = GetMenuState(menu, at as u32, MF_BYPOSITION);
                let number = GetMenuItemID(menu, at);
                if state & (MF_DISABLED.0 | MF_GRAYED.0) == 0 && number != 0 && number != u32::MAX {
                    let kind = Kind::Menu;
                    found.push((Control { kind, path, keys }, number));
                }
            }
        }
    }

    fn kept(id: u64) -> Vec<(Control, u32)> {
        // SAFETY: a window that is gone has no menu.
        let menu = unsafe { GetMenu(window(id)) };
        let mut found = Vec::new();
        if !menu.is_invalid() {
            items(menu, &[], &mut found);
        }
        found
    }

    /// The elements of one kind in a window. Only on [`beside`]'s thread.
    fn elements(
        id: u64,
        kind: UIA_CONTROLTYPE_ID,
    ) -> windows::core::Result<Vec<(String, IUIAutomationElement)>> {
        // SAFETY: COM was begun on this thread; what is asked of an element
        // that is gone is an error.
        unsafe {
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
            let any = uia.CreateTrueCondition()?;
            let mut found = Vec::new();
            let mut next = vec![(uia.ElementFromHandle(window(id))?, 0)];
            let mut seen = 0;
            // (Level by level, so that the page a browser shows can be left
            // out: looking into it is slow, and its tabs are not meant.)
            while let Some((element, deep)) = next.pop() {
                let Ok(under) = element.FindAll(TreeScope_Children, &any) else {
                    continue;
                };
                // (From the last to the first: they are taken from the end.)
                for at in (0..under.Length()?).rev() {
                    let Ok(one) = under.GetElement(at) else {
                        continue;
                    };
                    seen += 1;
                    let Ok(its) = one.CurrentControlType() else {
                        continue;
                    };
                    if its != UIA_DocumentControlTypeId && deep < DEEPEST {
                        next.push((one, deep + 1));
                    }
                }
                if deep > 0 && element.CurrentControlType()? == kind {
                    let name = String::from_utf16_lossy(&element.CurrentName()?);
                    if !name.trim().is_empty() {
                        found.push((name.trim().to_string(), element));
                    }
                }
                if seen > MOST {
                    break;
                }
            }
            Ok(found)
        }
    }

    /// Ask on a thread of its own, where COM is as this needs it.
    fn beside<T: Send>(ask: impl FnOnce() -> T + Send) -> Option<T> {
        std::thread::scope(|all| {
            let asked = all.spawn(|| {
                // SAFETY: ended on this thread below, where it was begun.
                let begun = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
                let found = ask();
                if begun {
                    // SAFETY: what was begun above, once, on this thread.
                    unsafe { CoUninitialize() };
                }
                found
            });
            asked.join().ok()
        })
    }

    fn controls(id: u64, kind: Kind) -> Vec<Control> {
        let of = match kind {
            Kind::Tab => UIA_TabItemControlTypeId,
            _ => UIA_MenuItemControlTypeId,
        };
        let names = beside(|| {
            let found = elements(id, of).unwrap_or_default();
            found.into_iter().map(|(name, _)| name).collect::<Vec<_>>()
        });
        let names = names.unwrap_or_default().into_iter();
        names
            .map(|name| Control {
                kind,
                path: vec![name],
                keys: String::new(),
            })
            .collect()
    }

    /// The items of a window's menus that can be pressed now.
    pub fn menu(id: u64) -> Vec<Control> {
        let kept = kept(id);
        if kept.is_empty() {
            return controls(id, Kind::Drawn);
        }
        kept.into_iter().map(|(control, _)| control).collect()
    }

    /// The tabs of a window.
    pub fn tabs(id: u64) -> Vec<Control> {
        controls(id, Kind::Tab)
    }

    /// Press one. It is looked for again: what it was may be gone.
    pub fn press(id: u64, control: &Control) -> Result<(), String> {
        let gone = || format!("{} is not there any more", control.path.join(" \u{203a} "));
        if control.kind == Kind::Menu {
            let found = kept(id).into_iter().find(|(one, _)| one == control);
            let (_, number) = found.ok_or_else(gone)?;
            // SAFETY: no pointers; a window that is gone is an error.
            let sent = unsafe {
                PostMessageW(
                    Some(window(id)),
                    WM_COMMAND,
                    WPARAM((number & 0xffff) as usize),
                    LPARAM(0),
                )
            };
            return sent.map_err(|error| error.message().to_string());
        }
        let of = match control.kind {
            Kind::Tab => UIA_TabItemControlTypeId,
            _ => UIA_MenuItemControlTypeId,
        };
        if let (Kind::Drawn, [title, name]) = (control.kind, &control.path[..]) {
            let pressed = beside(|| {
                let (menu, items) = opened(id, title)?;
                let found = items.into_iter().find(|item| item.name == *name);
                let Some(item) = found else {
                    close(&menu);
                    return Err(gone());
                };
                press_element(&item.element)
            });
            return pressed.unwrap_or_else(|| Err("It could not be asked".to_string()));
        }
        let pressed = beside(|| {
            let found = elements(id, of).map_err(|error| error.message().to_string())?;
            let same = |(name, _): &(String, _)| control.path.first() == Some(name);
            let (_, element) = found.into_iter().find(same).ok_or_else(gone)?;
            press_element(&element)
        });
        pressed.unwrap_or_else(|| Err("It could not be asked".to_string()))
    }

    fn press_element(element: &IUIAutomationElement) -> Result<(), String> {
        // SAFETY: as in `elements`: this thread has COM.
        unsafe {
            let select = element
                .GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(
                    UIA_SelectionItemPatternId,
                )
                .and_then(|pattern| pattern.Select());
            select
                .or_else(|_| {
                    element
                        .GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
                        .and_then(|pattern| pattern.Invoke())
                })
                .or_else(|_| expand(element))
                .map_err(|error| error.message().to_string())
        }
    }

    fn expand(element: &IUIAutomationElement) -> windows::core::Result<()> {
        // SAFETY: as in `elements`: this thread has COM.
        unsafe {
            let id = UIA_ExpandCollapsePatternId;
            element
                .GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(id)?
                .Expand()
        }
    }

    /// Put a menu away again.
    fn close(menu: &IUIAutomationElement) {
        // SAFETY: as in `elements`: this thread has COM.
        let closed = unsafe {
            let id = UIA_ExpandCollapsePatternId;
            menu.GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(id)
                .and_then(|pattern| pattern.Collapse())
        };
        if closed.is_err() {
            crate::every_key::press_chord(&[0x1B]);
        }
    }

    /// An item of a menu that is open.
    struct Item {
        name: String,
        keys: String,
        element: IUIAutomationElement,
    }

    /// The visible windows of the program a window belongs to.
    fn windows_beside(id: u64) -> Vec<u64> {
        struct Looked {
            process: u32,
            found: Vec<u64>,
        }
        unsafe extern "system" fn one(window: HWND, looked: LPARAM) -> BOOL {
            // SAFETY: the address of `looked` below, which outlives the call.
            let looked = unsafe { &mut *(looked.0 as *mut Looked) };
            let mut process = 0;
            // SAFETY: plain questions; the number is ours.
            unsafe {
                GetWindowThreadProcessId(window, Some(&mut process));
                if process == looked.process && IsWindowVisible(window).as_bool() {
                    looked.found.push(window.0 as isize as u64);
                }
            }
            true.into()
        }
        let mut looked = Looked {
            process: 0,
            found: Vec::new(),
        };
        // SAFETY: as above; the function is called before this returns.
        unsafe {
            GetWindowThreadProcessId(window(id), Some(&mut looked.process));
            let _ = EnumWindows(Some(one), LPARAM(&mut looked as *mut Looked as isize));
        }
        looked.found
    }

    /// The items there are under an element, as a menu that is open has them.
    fn items_of(
        uia: &IUIAutomation,
        element: &IUIAutomationElement,
    ) -> windows::core::Result<Vec<Item>> {
        // SAFETY: as in `elements`: this thread has COM.
        unsafe {
            let kind = VARIANT::from(UIA_MenuItemControlTypeId.0);
            let is_item = uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &kind)?;
            let all = element.FindAll(TreeScope_Descendants, &is_item)?;
            let mut found = Vec::new();
            for at in 0..all.Length()? {
                let one = all.GetElement(at)?;
                let name = String::from_utf16_lossy(&one.CurrentName()?);
                if name.trim().is_empty() || !one.CurrentIsEnabled()?.as_bool() {
                    continue;
                }
                let keys = one.CurrentAcceleratorKey().unwrap_or_default();
                found.push(Item {
                    name: name.trim().to_string(),
                    keys: String::from_utf16_lossy(&keys).trim().to_string(),
                    element: one,
                });
            }
            Ok(found)
        }
    }

    /// Open the menu of this title, and wait for what is in it: under it, or
    /// in a window of its own. Only on [`beside`]'s thread.
    fn opened(id: u64, title: &str) -> Result<(IUIAutomationElement, Vec<Item>), String> {
        let said = |error: windows::core::Error| error.message().to_string();
        let found = elements(id, UIA_MenuItemControlTypeId).map_err(said)?;
        let (_, menu) = found
            .into_iter()
            .find(|(name, _)| name == title)
            .ok_or_else(|| format!("{title} is not there any more"))?;
        // SAFETY: as in `elements`: this thread has COM.
        let uia: IUIAutomation =
            unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }
                .map_err(said)?;
        let before = windows_beside(id);
        expand(&menu).or_else(|_| press_element(&menu))?;
        let begun = Instant::now();
        while begun.elapsed() < OPENS {
            // (The menu that opens is another window, which nothing tells of here.)
            std::thread::sleep(Duration::from_millis(40));
            let mut items = items_of(&uia, &menu).unwrap_or_default();
            if items.is_empty() {
                let new = windows_beside(id).into_iter();
                for shown in new.filter(|one| !before.contains(one)) {
                    // SAFETY: as above; a window that is gone is an error.
                    let root = unsafe { uia.ElementFromHandle(window(shown)) };
                    items.extend(
                        root.and_then(|root| items_of(&uia, &root))
                            .unwrap_or_default(),
                    );
                }
            }
            if !items.is_empty() {
                return Ok((menu, items));
            }
        }
        Ok((menu, Vec::new()))
    }

    /// What is in a menu that the program draws itself: it is opened, read
    /// and closed. One of which nothing can be read stays open.
    pub fn within(id: u64, title: &str) -> Result<Vec<Control>, String> {
        let read = beside(|| {
            let (menu, items) = opened(id, title)?;
            let all: Vec<Control> = items
                .into_iter()
                .map(|item| Control {
                    kind: Kind::Drawn,
                    path: vec![title.to_string(), item.name],
                    keys: item.keys,
                })
                .collect();
            if !all.is_empty() {
                close(&menu);
            }
            Ok(all)
        });
        read.unwrap_or_else(|| Err("It could not be asked".to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_menus_text_is_its_name_and_its_keys() {
        let said = |text: &str| {
            let (name, keys) = named(text);
            format!("{name}|{keys}")
        };
        assert_eq!(said("&Save\tCtrl+S"), "Save|Ctrl+S");
        assert_eq!(said("Find && replace..."), "Find & replace...|");
        assert_eq!(said("&"), "|");
    }

    /// A window of this test's own, with a menu as old programs have it.
    #[cfg(windows)]
    #[test]
    fn a_menus_items_are_found_and_pressed() {
        use windows::core::w;
        use windows::Win32::UI::WindowsAndMessaging::*;
        // SAFETY: all of it is this test's own, made and ended here.
        unsafe {
            let (bar, file, more) = (
                CreateMenu().unwrap(),
                CreatePopupMenu().unwrap(),
                CreatePopupMenu().unwrap(),
            );
            AppendMenuW(more, MF_STRING, 42, w!("As &picture\tF9")).unwrap();
            AppendMenuW(file, MF_STRING, 41, w!("&Save\tCtrl+S")).unwrap();
            AppendMenuW(file, MF_STRING | MF_GRAYED, 43, w!("&Print")).unwrap();
            AppendMenuW(file, MF_SEPARATOR, 0, None).unwrap();
            AppendMenuW(file, MF_POPUP, more.0 as usize, w!("&Export")).unwrap();
            AppendMenuW(bar, MF_POPUP, file.0 as usize, w!("&File")).unwrap();
            let window = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!("gevrek's test"),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                200,
                100,
                None,
                Some(bar),
                None,
                None,
            )
            .unwrap();
            let id = window.0 as isize as u64;
            let found = menu(id);
            let names: Vec<String> = found.iter().map(|one| one.path.join("/")).collect();
            assert_eq!(names, ["File/Save", "File/Export/As picture"]);
            assert_eq!(found[1].keys, "F9");
            press(id, &found[1]).unwrap();
            let mut message = MSG::default();
            assert!(PeekMessageW(
                &mut message,
                Some(window),
                WM_COMMAND,
                WM_COMMAND,
                PM_REMOVE
            )
            .as_bool());
            assert_eq!(message.wParam.0, 42);
            let other = Control {
                path: vec!["File".to_string(), "Gone".to_string()],
                ..found[0].clone()
            };
            assert!(press(id, &other).is_err());
            DestroyWindow(window).unwrap();
        }
    }

    /// The tabs of this machine's own windows, by their number alone.
    #[cfg(windows)]
    #[test]
    #[ignore = "looks at the windows of this desktop: GEVREK_LOOK_WINDOW=<number>"]
    fn the_tabs_of_a_window_are_counted() {
        let id = std::env::var("GEVREK_LOOK_WINDOW").unwrap();
        let begun = std::time::Instant::now();
        let id = id.parse().unwrap();
        println!("{} tabs in {:?}", tabs(id).len(), begun.elapsed());
        println!("{} menu items in {:?}", menu(id).len(), begun.elapsed());
    }

    /// A window of WPF's, whose menus are drawn by the program. (It stands at
    /// the edge of the screen for a few seconds and does not take the
    /// keyboard.)
    #[cfg(windows)]
    #[test]
    #[ignore = "opens a window of PowerShell's"]
    fn a_menu_a_program_draws_is_opened_read_and_pressed() {
        use windows::core::HSTRING;
        use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
        let title = format!("gevrek's menus {}", std::process::id());
        let script = format!(
            r#"Add-Type -AssemblyName PresentationFramework
            [xml]$x = @"
            <Window xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation" Title="{title}"
              Width="240" Height="90" Left="0" Top="0" ShowActivated="False" ShowInTaskbar="False">
              <Menu><MenuItem Header="File"><MenuItem Header="Save" InputGestureText="Ctrl+S"/>
                <MenuItem Header="Not now" IsEnabled="False"/><MenuItem Header="Say so"/></MenuItem>
                <MenuItem Header="Edit"><MenuItem Header="Undo"/></MenuItem></Menu></Window>
"@
            $w = [Windows.Markup.XamlReader]::Load((New-Object System.Xml.XmlNodeReader $x))
            $w.Content.Items[0].Items[2].Add_Click({{ [Console]::WriteLine('said'); $w.Close() }})
            $null = $w.ShowDialog()"#
        );
        let mut program = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-STA", "-Command", "-"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let file = std::env::temp_dir().join(format!("gevrek-menus-{}.ps1", std::process::id()));
        std::fs::write(&file, script.replace("            [xml]", "[xml]")).unwrap();
        {
            use std::io::Write;
            let mut input = program.stdin.take().unwrap();
            writeln!(input, "& '{}'", file.display()).unwrap();
        }
        let begun = std::time::Instant::now();
        let id = loop {
            // SAFETY: a plain question.
            if let Ok(window) = unsafe { FindWindowW(None, &HSTRING::from(title.as_str())) } {
                break window.0 as isize as u64;
            }
            assert!(begun.elapsed().as_secs() < 20, "no window came");
            std::thread::sleep(std::time::Duration::from_millis(100));
        };
        std::thread::sleep(std::time::Duration::from_millis(700));
        let titles: Vec<_> = menu(id).into_iter().map(|one| one.path.join("/")).collect();
        println!("{titles:?}");
        let asked = std::time::Instant::now();
        let items = within(id, "File");
        println!("{items:?} in {:?}", asked.elapsed());
        let pressed = items.clone().map(|items| press(id, items.last().unwrap()));
        println!("{pressed:?}");
        std::thread::sleep(std::time::Duration::from_millis(500));
        let _ = program.kill();
        let said = program.wait_with_output().unwrap().stdout;
        let _ = std::fs::remove_file(&file);
        assert!(titles.contains(&"File".to_string()), "{titles:?}");
        let names: Vec<_> = items
            .unwrap()
            .iter()
            .map(|one| one.path.join("/"))
            .collect();
        assert_eq!(names, ["File/Save", "File/Say so"]);
        assert!(String::from_utf8_lossy(&said).contains("said"));
    }
}
