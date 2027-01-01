//! The words in a picture: by Windows' own reading of them, elsewhere by
//! `tesseract`, where it is installed. On this machine, both.

/// What the square codes (QR) in a picture say, one on a line.
pub fn codes(picture: &[u8]) -> Option<String> {
    let grey = image::load_from_memory(picture).ok()?.to_luma8();
    let (width, height) = (grey.width() as usize, grey.height() as usize);
    codes_in(width, height, |x, y| {
        grey.get_pixel(x as u32, y as u32).0[0]
    })
}

/// The same, of a picture's lightness at each place.
pub(crate) fn codes_in(
    width: usize,
    height: usize,
    light: impl FnMut(usize, usize) -> u8,
) -> Option<String> {
    let mut seen = rqrr::PreparedImage::prepare_from_greyscale(width, height, light);
    let found = seen.detect_grids();
    let said: Vec<String> = found
        .iter()
        .filter_map(|code| code.decode().ok())
        .map(|(_, text)| text)
        .collect();
    (!said.is_empty()).then(|| said.join("\n"))
}

/// What stands in a picture (a file of any kind that is read), or why it
/// cannot be said. A code in it goes before the words around it.
pub fn words(picture: &[u8]) -> Result<String, String> {
    if let Some(said) = codes(picture) {
        return Ok(said);
    }
    let said = read(picture)?;
    let said = said.trim();
    if said.is_empty() {
        return Err("There are no words in it".to_string());
    }
    Ok(said.to_string())
}

#[cfg(windows)]
fn read(picture: &[u8]) -> Result<String, String> {
    use windows::Graphics::Imaging::BitmapDecoder;
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()
        .map_err(|_| "Windows reads none of your languages from pictures".to_string())?;
    let read = || -> windows::core::Result<String> {
        let stream = InMemoryRandomAccessStream::new()?;
        let writer = DataWriter::CreateDataWriter(&stream)?;
        writer.WriteBytes(picture)?;
        writer.StoreAsync()?.join()?;
        writer.DetachStream()?;
        stream.Seek(0)?;
        let decoder = BitmapDecoder::CreateAsync(&stream)?.join()?;
        let bitmap = decoder.GetSoftwareBitmapAsync()?.join()?;
        let result = engine.RecognizeAsync(&bitmap)?.join()?;
        let mut lines = Vec::new();
        for line in result.Lines()? {
            lines.push(line.Text()?.to_string_lossy());
        }
        Ok(lines.join("\n"))
    };
    read().map_err(|error| format!("The picture cannot be read: {error}"))
}

#[cfg(not(windows))]
fn read(picture: &[u8]) -> Result<String, String> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut child = Command::new("tesseract")
        .args(["stdin", "stdout"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "tesseract has to be installed to read a picture".to_string())?;
    let given = child.stdin.take();
    let picture = picture.to_vec();
    // (On a thread of its own: it may write before it has read it all.)
    let writes = std::thread::spawn(move || {
        given.map(|mut given| given.write_all(&picture));
    });
    let done = child
        .wait_with_output()
        .map_err(|error| error.to_string())?;
    let _ = writes.join();
    if !done.status.success() {
        return Err("tesseract could not read the picture".to_string());
    }
    Ok(String::from_utf8_lossy(&done.stdout).into_owned())
}

/// The colour under the pointer once Ctrl is pressed (`#40e0d0`); an error
/// where Escape was, or nothing for half a minute.
#[cfg(windows)]
pub fn colour_at_pointer() -> Result<String, String> {
    use std::time::{Duration, Instant};
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{GetDC, GetPixel, ReleaseDC};
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
    // SAFETY: plain questions with no preconditions.
    let down = |key: i32| unsafe { GetAsyncKeyState(key) } < 0;
    let begun = Instant::now();
    // (The Ctrl of what chose this is let go first.)
    let mut free = false;
    loop {
        if down(0x1B) || begun.elapsed() > Duration::from_secs(30) {
            return Err("No colour was picked".to_string());
        }
        free |= !down(0x11);
        if free && down(0x11) {
            break;
        }
        // (The keys are asked for: whose window they go to is not ours.)
        std::thread::sleep(Duration::from_millis(15));
    }
    let mut at = POINT::default();
    // SAFETY: the point is ours; the screen's device is given back.
    let dot = unsafe {
        GetCursorPos(&mut at).map_err(|error| error.to_string())?;
        let screen = GetDC(None);
        let dot = GetPixel(screen, at.x, at.y);
        ReleaseDC(None, screen);
        dot.0
    };
    if dot == u32::MAX {
        return Err("There is no colour there".to_string());
    }
    let [red, green, blue, _] = dot.to_le_bytes();
    Ok(format!("#{red:02x}{green:02x}{blue:02x}"))
}

#[cfg(all(test, windows))]
mod tests {

    #[test]
    fn a_code_says_what_was_written_into_it() {
        let code = qrcode::QrCode::new("https://example.org/a?b=1").unwrap();
        let (side, dots) = (code.width() as u32, code.to_colors());
        // (With its white edge, each dot six wide.)
        let picture = image::GrayImage::from_fn((side + 8) * 6, (side + 8) * 6, |x, y| {
            let (x, y) = ((x / 6).wrapping_sub(4), (y / 6).wrapping_sub(4));
            let dark = x < side && y < side && dots[(y * side + x) as usize] == qrcode::Color::Dark;
            image::Luma([if dark { 0 } else { 255 }])
        });
        let mut file = std::io::Cursor::new(Vec::new());
        picture
            .write_to(&mut file, image::ImageFormat::Png)
            .unwrap();
        let said = super::words(file.get_ref());
        assert_eq!(said.as_deref(), Ok("https://example.org/a?b=1"));
        let empty = image::GrayImage::from_pixel(50, 50, image::Luma([255]));
        let mut file = std::io::Cursor::new(Vec::new());
        empty.write_to(&mut file, image::ImageFormat::Png).unwrap();
        assert_eq!(super::codes(file.get_ref()), None);
    }

    /// Say what stands in the picture `GEVREK_LOOK_PICTURE` names.
    #[test]
    #[ignore = "reads a picture of the person's"]
    fn a_picture_is_read() {
        let file = std::env::var("GEVREK_LOOK_PICTURE").expect("a file");
        println!("{}", super::words(&std::fs::read(file).unwrap()).unwrap());
    }

    #[test]
    fn a_picture_without_words_or_no_picture_is_told() {
        assert!(super::words(b"no picture").is_err());
    }
}
