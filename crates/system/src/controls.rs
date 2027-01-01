//! What the windows of other programs can be told to do: the items of their
//! menus, and their tabs (a browser's, the file manager's, the terminal's).
//!
//! Windows only. Menus of the old kind are read and pressed as Windows
//! keeps them; the rest by what programs tell screen readers (UI
//! Automation). The page a browser shows is not looked into.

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
    /// A menu that the program draws itself.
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
pub use windows_own::{menu, press, tabs};

#[cfg(windows)]
mod windows_own {
    use super::{named, Control, Kind};
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_MULTITHREADED,
    };
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationExpandCollapsePattern,
        IUIAutomationInvokePattern, IUIAutomationSelectionItemPattern, TreeScope_Children,
        UIA_DocumentControlTypeId, UIA_ExpandCollapsePatternId, UIA_InvokePatternId,
        UIA_MenuItemControlTypeId, UIA_SelectionItemPatternId, UIA_TabItemControlTypeId,
        UIA_CONTROLTYPE_ID,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetMenu, GetMenuItemCount, GetMenuItemID, GetMenuState, GetMenuStringW, GetSubMenu,
        PostMessageW, HMENU, MF_BYPOSITION, MF_DISABLED, MF_GRAYED, WM_COMMAND,
    };

    /// How many elements of a window are looked at, and how deep.
    const MOST: usize = 1500;
    const DEEPEST: usize = 14;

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
        let pressed = beside(|| {
            let found = elements(id, of).map_err(|error| error.message().to_string())?;
            let same = |(name, _): &(String, _)| control.path.first() == Some(name);
            let (_, element) = found.into_iter().find(same).ok_or_else(gone)?;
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
                    .or_else(|_| {
                        element
                            .GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(
                                UIA_ExpandCollapsePatternId,
                            )
                            .and_then(|pattern| pattern.Expand())
                    })
                    .map_err(|error| error.message().to_string())
            }
        });
        pressed.unwrap_or_else(|| Err("It could not be asked".to_string()))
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
}
