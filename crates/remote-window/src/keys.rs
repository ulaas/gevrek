//! A key here as it is told to the other machine: which key it is (a PC
//! keyboard's scan code, the ones with a prefix having the highest bit set),
//! so that the layout there says what it types.

use winit::keyboard::{Key, KeyCode, PhysicalKey};

/// 0: a key such a keyboard has not.
pub fn code(key: PhysicalKey) -> u32 {
    use KeyCode::*;
    let PhysicalKey::Code(key) = key else {
        return 0;
    };
    match key {
        Escape => 0x01,
        Digit1 => 0x02,
        Digit2 => 0x03,
        Digit3 => 0x04,
        Digit4 => 0x05,
        Digit5 => 0x06,
        Digit6 => 0x07,
        Digit7 => 0x08,
        Digit8 => 0x09,
        Digit9 => 0x0a,
        Digit0 => 0x0b,
        Minus => 0x0c,
        Equal => 0x0d,
        Backspace => 0x0e,
        Tab => 0x0f,
        KeyQ => 0x10,
        KeyW => 0x11,
        KeyE => 0x12,
        KeyR => 0x13,
        KeyT => 0x14,
        KeyY => 0x15,
        KeyU => 0x16,
        KeyI => 0x17,
        KeyO => 0x18,
        KeyP => 0x19,
        BracketLeft => 0x1a,
        BracketRight => 0x1b,
        Enter => 0x1c,
        ControlLeft => 0x1d,
        KeyA => 0x1e,
        KeyS => 0x1f,
        KeyD => 0x20,
        KeyF => 0x21,
        KeyG => 0x22,
        KeyH => 0x23,
        KeyJ => 0x24,
        KeyK => 0x25,
        KeyL => 0x26,
        Semicolon => 0x27,
        Quote => 0x28,
        Backquote => 0x29,
        ShiftLeft => 0x2a,
        Backslash => 0x2b,
        KeyZ => 0x2c,
        KeyX => 0x2d,
        KeyC => 0x2e,
        KeyV => 0x2f,
        KeyB => 0x30,
        KeyN => 0x31,
        KeyM => 0x32,
        Comma => 0x33,
        Period => 0x34,
        Slash => 0x35,
        ShiftRight => 0x36,
        NumpadMultiply => 0x37,
        AltLeft => 0x38,
        Space => 0x39,
        CapsLock => 0x3a,
        F1 => 0x3b,
        F2 => 0x3c,
        F3 => 0x3d,
        F4 => 0x3e,
        F5 => 0x3f,
        F6 => 0x40,
        F7 => 0x41,
        F8 => 0x42,
        F9 => 0x43,
        F10 => 0x44,
        NumLock => 0x45,
        ScrollLock => 0x46,
        Numpad7 => 0x47,
        Numpad8 => 0x48,
        Numpad9 => 0x49,
        NumpadSubtract => 0x4a,
        Numpad4 => 0x4b,
        Numpad5 => 0x4c,
        Numpad6 => 0x4d,
        NumpadAdd => 0x4e,
        Numpad1 => 0x4f,
        Numpad2 => 0x50,
        Numpad3 => 0x51,
        Numpad0 => 0x52,
        NumpadDecimal => 0x53,
        IntlBackslash => 0x56,
        F11 => 0x57,
        F12 => 0x58,
        KanaMode => 0x70,
        IntlRo => 0x73,
        Convert => 0x79,
        NonConvert => 0x7b,
        IntlYen => 0x7d,
        MediaTrackPrevious => 0x90,
        MediaTrackNext => 0x99,
        NumpadEnter => 0x9c,
        ControlRight => 0x9d,
        AudioVolumeMute => 0xa0,
        MediaPlayPause => 0xa2,
        MediaStop => 0xa4,
        AudioVolumeDown => 0xae,
        AudioVolumeUp => 0xb0,
        NumpadDivide => 0xb5,
        PrintScreen => 0xb7,
        AltRight => 0xb8,
        Pause => 0xc6,
        Home => 0xc7,
        ArrowUp => 0xc8,
        PageUp => 0xc9,
        ArrowLeft => 0xcb,
        ArrowRight => 0xcd,
        End => 0xcf,
        ArrowDown => 0xd0,
        PageDown => 0xd1,
        Insert => 0xd2,
        Delete => 0xd3,
        SuperLeft => 0xdb,
        SuperRight => 0xdc,
        ContextMenu => 0xdd,
        _ => 0,
    }
}

/// What it types here (an X11 keysym), for a key that has no number. 0:
/// nothing that has one.
pub fn sym(key: &Key) -> u32 {
    let Key::Character(text) = key else {
        return 0;
    };
    match text.chars().next().map(u32::from) {
        Some(letter @ (0x20..=0x7e | 0xa0..=0xff)) => letter,
        Some(letter @ 0x100..) => 0x0100_0000 | letter,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_and_a_letter_have_their_numbers() {
        assert_eq!(code(PhysicalKey::Code(KeyCode::KeyA)), 0x1e);
        assert_eq!(code(PhysicalKey::Code(KeyCode::ArrowUp)), 0xc8);
        assert_eq!(code(PhysicalKey::Code(KeyCode::F24)), 0);
        assert_eq!(sym(&Key::Character("a".into())), 0x61);
        assert_eq!(sym(&Key::Character("ğ".into())), 0x0100_011f);
        assert_eq!(sym(&Key::Character("ö".into())), 0xf6);
    }
}
