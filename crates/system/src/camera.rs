//! The camera: a live picture of it, what a code that is held up says, and
//! a photo. It is on for as long as a [`Camera`] is kept and looked at.
//!
//! On Windows the system's own capture is asked, on Linux the devices of
//! the kernel (`/dev/video*`). macOS has no way here yet.
//!
//! `GEVREK_CAMERA_PICTURE` names a picture that is shown in place of every
//! camera, for automated checks.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// One picture of a camera's: red, green, blue and a full last byte for
/// each dot, as the camera sees it (not mirrored).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<Vec<u8>>,
}

/// A camera: what the system knows it by, and its name.
type Known = (String, String);

/// What is known while a camera is on.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Seen {
    /// The names of all cameras.
    pub names: Vec<String>,
    /// Which of them is on.
    pub on: Option<usize>,
    pub frame: Option<Frame>,
    /// Counted up with each picture.
    pub count: u64,
    /// What the code said that was held up last.
    pub code: Option<String>,
    /// Why there is no picture.
    pub why: Option<String>,
}

struct Shared {
    stop: AtomicBool,
    /// When the picture was asked for last.
    looked: Mutex<Instant>,
    /// A part of the name of the camera that is wanted.
    wanted: Mutex<String>,
    seen: Mutex<Seen>,
}

fn held<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A camera that is on. It goes off when this is dropped.
pub struct Camera {
    shared: Arc<Shared>,
}

/// So wide is a picture at the most, where the camera has a choice.
#[cfg(any(windows, target_os = "linux", test))]
const WIDEST: u32 = 1280;

/// So long a camera may take until its first picture, and between two.
#[cfg(any(windows, target_os = "linux", test))]
const PATIENCE: Duration = Duration::from_secs(8);

/// So long it stays on while nobody looks: a window can go without its
/// program being told.
const UNSEEN: Duration = Duration::from_secs(3);

impl Camera {
    /// Switch on the camera with this in its name, else the first.
    pub fn on(wanted: &str) -> Self {
        let shared = Arc::new(Shared {
            stop: AtomicBool::new(false),
            looked: Mutex::new(Instant::now()),
            wanted: Mutex::new(wanted.to_string()),
            seen: Mutex::default(),
        });
        let films = shared.clone();
        std::thread::spawn(move || films.film());
        let reads = shared.clone();
        std::thread::spawn(move || reads.read_codes());
        Self { shared }
    }

    /// Another one is wanted.
    pub fn want(&self, name: &str) {
        let mut wanted = held(&self.shared.wanted);
        if *wanted != name {
            *wanted = name.to_string();
        }
    }

    /// It went off, as nobody looked at it for a while.
    pub fn is_off(&self) -> bool {
        self.shared.stops()
    }

    pub fn seen(&self) -> Seen {
        *held(&self.shared.looked) = Instant::now();
        held(&self.shared.seen).clone()
    }
}

impl Drop for Camera {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
    }
}

/// How likely a person means this one when they say none: what hangs on
/// the computer and is called a camera goes before cards that take in a
/// picture, and before those that only a program makes up.
fn likely((id, name): &Known) -> u8 {
    let (id, name) = (id.to_lowercase(), name.to_lowercase());
    let is_real = id.contains("usb#") || id.starts_with("/dev/");
    let is_made_up = ["virtual", "obs", "ndi"]
        .iter()
        .any(|word| name.split_whitespace().any(|one| one == *word));
    2 * u8::from(is_real) + u8::from(name.contains("cam")) + u8::from(!is_made_up)
}

/// Which of the cameras is meant: the first with the words in its name,
/// else the first.
fn meant(names: &[String], words: &str) -> usize {
    let words = words.trim().to_lowercase();
    names
        .iter()
        .position(|name| name.to_lowercase().contains(&words))
        .unwrap_or(0)
}

impl Shared {
    fn stops(&self) -> bool {
        if held(&self.looked).elapsed() > UNSEEN {
            self.stop.store(true, Ordering::Relaxed);
        }
        self.stop.load(Ordering::Relaxed)
    }

    fn film(&self) {
        let made_up = std::env::var_os("GEVREK_CAMERA_PICTURE").map(PathBuf::from);
        let all: Result<Vec<Known>, String> = match &made_up {
            Some(_) => Ok(vec![(String::new(), "Made up".to_string())]),
            None => system::cameras(),
        };
        let all = match all {
            Ok(mut all) if !all.is_empty() => {
                all.sort_by_key(|one| std::cmp::Reverse(likely(one)));
                all
            }
            none => {
                let why = none.err();
                let why = why.unwrap_or_else(|| "No camera is connected".to_string());
                held(&self.seen).why = Some(why);
                return;
            }
        };
        let names: Vec<String> = all.iter().map(|(_, name)| name.clone()).collect();
        held(&self.seen).names.clone_from(&names);
        while !self.stops() {
            let which = meant(&names, &held(&self.wanted));
            {
                let mut seen = held(&self.seen);
                seen.on = Some(which);
                seen.frame = None;
                seen.why = None;
            }
            let ends = || self.stops() || meant(&names, &held(&self.wanted)) != which;
            let mut give = |frame: Frame| {
                let mut seen = held(&self.seen);
                seen.frame = Some(frame);
                seen.count += 1;
            };
            let filmed = match &made_up {
                Some(file) => still(file, &ends, &mut give),
                None => system::film(&all[which].0, &ends, &mut give),
            };
            if let Err(why) = filmed {
                let mut seen = held(&self.seen);
                seen.frame = None;
                seen.why = Some(why);
                drop(seen);
                // (Not tried again and again: until another one is wanted.)
                while !ends() {
                    // (Ended by whoever watches, who only leaves.)
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        }
    }

    /// Codes are looked for beside the filming: it does not wait for them.
    fn read_codes(&self) {
        let mut last = 0;
        while !self.stops() {
            // (A code is looked for a few times a second, not in each picture.)
            std::thread::sleep(Duration::from_millis(200));
            let (count, frame) = {
                let seen = held(&self.seen);
                (seen.count, seen.frame.clone())
            };
            let Some(frame) = frame.filter(|_| count != last) else {
                continue;
            };
            last = count;
            if let Some(code) = code_in(&frame) {
                held(&self.seen).code = Some(code);
            }
        }
    }
}

/// What a code in the picture says.
fn code_in(frame: &Frame) -> Option<String> {
    let grey: Vec<u8> = frame
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&[red, green, blue, _]| {
            ((u32::from(red) * 77 + u32::from(green) * 150 + u32::from(blue) * 29) >> 8) as u8
        })
        .collect();
    crate::read_picture::codes_in(frame.width as usize, frame.height as usize, |x, y| {
        grey[y * frame.width as usize + x]
    })
}

/// A picture of a file in place of a camera's.
fn still(file: &Path, ends: &dyn Fn() -> bool, give: &mut dyn FnMut(Frame)) -> Result<(), String> {
    let picture = image::open(file).map_err(|error| error.to_string())?;
    let picture = picture.to_rgba8();
    let frame = Frame {
        width: picture.width(),
        height: picture.height(),
        rgba: Arc::new(picture.into_raw()),
    };
    while !ends() {
        give(frame.clone());
        std::thread::sleep(Duration::from_millis(33));
    }
    Ok(())
}

/// Write a photo into a folder, named by the time (`stamp`), and say where
/// it is.
pub fn save(frame: &Frame, folder: &Path, stamp: &str) -> Result<PathBuf, String> {
    let told = |error: &dyn std::fmt::Display| format!("{}: {error}", folder.display());
    std::fs::create_dir_all(folder).map_err(|error| told(&error))?;
    let named = |number: usize| match number {
        1 => folder.join(format!("Photo {stamp}.png")),
        _ => folder.join(format!("Photo {stamp} ({number}).png")),
    };
    let path = (1..).map(named).find(|path| !path.exists());
    let path = path.unwrap_or_else(|| named(1));
    let kind = image::ExtendedColorType::Rgba8;
    image::save_buffer(&path, &frame.rgba, frame.width, frame.height, kind)
        .map_err(|error| told(&error))?;
    Ok(path)
}

/// Of the sizes a camera has the one to film in: the largest that is not
/// too wide, else the smallest.
#[cfg(any(windows, test))]
fn best(sizes: &[(u32, u32)]) -> Option<usize> {
    let all = || sizes.iter().enumerate();
    let area = |size: &(u32, u32)| u64::from(size.0) * u64::from(size.1);
    all()
        .filter(|(_, size)| size.0 <= WIDEST)
        .max_by_key(|(at, size)| (area(size), std::cmp::Reverse(*at)))
        .or_else(|| all().min_by_key(|(_, size)| area(size)))
        .map(|(at, _)| at)
}

#[cfg(windows)]
mod system {
    use super::*;
    use windows::core::{Result as Told, HSTRING};
    use windows::Devices::Enumeration::{DeviceClass, DeviceInformation};
    use windows::Media::Capture::Frames::{
        MediaFrameReaderStartStatus, MediaFrameSource, MediaFrameSourceKind,
    };
    use windows::Media::Capture::{
        MediaCapture, MediaCaptureInitializationSettings, MediaCaptureMemoryPreference,
        StreamingCaptureMode,
    };
    use windows::Media::MediaProperties::MediaEncodingSubtypes;
    use windows::Storage::Streams::{Buffer, DataReader};
    use windows::Win32::Foundation::E_ACCESSDENIED;

    fn why(error: windows::core::Error) -> String {
        match error.code() == E_ACCESSDENIED {
            true => {
                "Windows keeps the camera from programs (Settings, Privacy, Camera)".to_string()
            }
            false => format!("The camera cannot be used: {}", error.message()),
        }
    }

    pub fn cameras() -> Result<Vec<Known>, String> {
        let read = || -> Told<Vec<Known>> {
            let found = DeviceInformation::FindAllAsyncDeviceClass(DeviceClass::VideoCapture)?;
            let mut all = Vec::new();
            for one in found.join()? {
                all.push((one.Id()?.to_string_lossy(), one.Name()?.to_string_lossy()));
            }
            Ok(all)
        };
        read().map_err(why)
    }

    /// The camera's source of pictures in colour (some have one for depth
    /// or in infrared as well).
    fn colour(capture: &MediaCapture) -> Told<Option<MediaFrameSource>> {
        for source in capture.FrameSources()? {
            let source = source.Value()?;
            if source.Info()?.SourceKind()? == MediaFrameSourceKind::Color {
                return Ok(Some(source));
            }
        }
        Ok(None)
    }

    pub fn film(
        id: &str,
        ends: &dyn Fn() -> bool,
        give: &mut dyn FnMut(Frame),
    ) -> Result<(), String> {
        let capture = MediaCapture::new().map_err(why)?;
        let filmed = film_with(&capture, id, ends, give);
        // (Its light goes off now, and not when the last of it is let go.)
        let _ = capture.Close();
        filmed.map_err(why)?
    }

    fn film_with(
        capture: &MediaCapture,
        id: &str,
        ends: &dyn Fn() -> bool,
        give: &mut dyn FnMut(Frame),
    ) -> Told<Result<(), String>> {
        let settings = MediaCaptureInitializationSettings::new()?;
        settings.SetVideoDeviceId(&HSTRING::from(id))?;
        settings.SetStreamingCaptureMode(StreamingCaptureMode::Video)?;
        settings.SetMemoryPreference(MediaCaptureMemoryPreference::Cpu)?;
        capture.InitializeWithSettingsAsync(&settings)?.join()?;
        let Some(source) = colour(capture)? else {
            return Ok(Err("The camera has no picture in colour".to_string()));
        };
        let mut formats = Vec::new();
        for format in source.SupportedFormats()? {
            let video = format.VideoFormat()?;
            formats.push(((video.Width()?, video.Height()?), format));
        }
        let sizes: Vec<_> = formats.iter().map(|(size, _)| *size).collect();
        if let Some(at) = best(&sizes) {
            // (Where it does not take it, it stays as it is.)
            let _ = source
                .SetFormatAsync(&formats[at].1)
                .and_then(|set| set.join());
        }
        let kind = MediaEncodingSubtypes::Bgra8()?;
        let reader = capture
            .CreateFrameReaderWithSubtypeAsync(&source, &kind)?
            .join()?;
        if reader.StartAsync()?.join()? != MediaFrameReaderStartStatus::Success {
            return Ok(Err(
                "The camera does not start: another program may have it".to_string(),
            ));
        }
        let mut last = Instant::now();
        let mut stays = Ok(());
        while !ends() {
            // (None: there is no new one.)
            let bitmap = reader
                .TryAcquireLatestFrame()
                .and_then(|frame| frame.VideoMediaFrame())
                .and_then(|frame| frame.SoftwareBitmap());
            if let Ok(bitmap) = bitmap {
                let (width, height) = (bitmap.PixelWidth()? as u32, bitmap.PixelHeight()? as u32);
                let buffer = Buffer::Create(width * height * 4)?;
                bitmap.CopyToBuffer(&buffer)?;
                let mut rgba = vec![0; buffer.Length()? as usize];
                DataReader::FromBuffer(&buffer)?.ReadBytes(&mut rgba)?;
                let _ = bitmap.Close();
                for dot in rgba.as_chunks_mut::<4>().0 {
                    dot.swap(0, 2);
                    dot[3] = 255;
                }
                if rgba.len() == (width * height * 4) as usize {
                    last = Instant::now();
                    give(Frame {
                        width,
                        height,
                        rgba: Arc::new(rgba),
                    });
                }
            } else if last.elapsed() > PATIENCE {
                stays = Err("The camera gives no picture".to_string());
                break;
            }
            // (The pictures come on a thread of the system's; this one only looks whether they still do.)
            std::thread::sleep(Duration::from_millis(30));
        }
        let _ = reader.StopAsync().and_then(|stop| stop.join());
        Ok(stays)
    }
}

/// Two dots share their colour (`YUYV`): each of them in red, green, blue.
#[cfg(any(target_os = "linux", test))]
fn of_yuyv(bytes: &[u8], width: u32, height: u32, line: usize) -> Option<Frame> {
    let wide = width as usize * 2;
    let line = line.max(wide);
    let mut rgba = Vec::with_capacity(wide * 2 * height as usize);
    for row in 0..height as usize {
        let row = bytes.get(row * line..row * line + wide)?;
        for &[first, blue, second, red] in row.as_chunks::<4>().0 {
            let (blue, red) = (i32::from(blue) - 128, i32::from(red) - 128);
            for light in [first, second] {
                let light = 298 * (i32::from(light) - 16) + 128;
                let of = |part: i32| ((light + part) >> 8).clamp(0, 255) as u8;
                let green = -100 * blue - 208 * red;
                rgba.extend([of(409 * red), of(green), of(516 * blue), 255]);
            }
        }
    }
    (rgba.len() == wide * 2 * height as usize).then(|| Frame {
        width,
        height,
        rgba: Arc::new(rgba),
    })
}

#[cfg(target_os = "linux")]
mod system {
    //! Video4Linux, by its own calls (`linux/videodev2.h`).
    use super::*;
    use std::os::fd::AsRawFd;

    const CAPTURE: u32 = 1;
    const MAPPED: u32 = 1;
    const ANY_FIELD: u32 = 0;
    const YUYV: u32 = u32::from_le_bytes(*b"YUYV");
    const MJPG: u32 = u32::from_le_bytes(*b"MJPG");
    const JPEG: u32 = u32::from_le_bytes(*b"JPEG");
    const CAN_CAPTURE: u32 = 0x0000_0001;
    const CAN_STREAM: u32 = 0x0400_0000;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Capability {
        driver: [u8; 16],
        card: [u8; 32],
        bus: [u8; 32],
        version: u32,
        capabilities: u32,
        device: u32,
        reserved: [u32; 3],
    }

    /// The system's union of formats, of which only the picture's is used.
    /// (It holds pointers, so it begins where one can.)
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Format {
        kind: u32,
        of: Union,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    union Union {
        picture: Picture,
        room: [u8; 200],
        pointer: usize,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Picture {
        width: u32,
        height: u32,
        format: u32,
        field: u32,
        line: u32,
        size: u32,
        rest: [u32; 6],
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Request {
        count: u32,
        kind: u32,
        memory: u32,
        capabilities: u32,
        flags: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Filled {
        index: u32,
        kind: u32,
        used: u32,
        flags: u32,
        field: u32,
        time: libc::timeval,
        code: [u32; 4],
        sequence: u32,
        memory: u32,
        offset: Offset,
        length: u32,
        reserved: [u32; 2],
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    union Offset {
        offset: u32,
        pointer: usize,
    }

    /// The number of a call: which way it goes (1 to the system, 2 from
    /// it), how large what goes with it is, and which it is.
    const fn call<T>(way: u32, number: u32) -> u32 {
        way << 30 | (size_of::<T>() as u32) << 16 | (b'V' as u32) << 8 | number
    }

    fn ask<T>(file: &std::fs::File, way: u32, number: u32, with: &mut T) -> std::io::Result<()> {
        loop {
            // SAFETY: `with` is as large as the call's number says, and
            // lives until the call is back.
            let done = unsafe {
                libc::ioctl(
                    file.as_raw_fd(),
                    call::<T>(way, number) as _,
                    std::ptr::from_mut(with),
                )
            };
            if done != -1 {
                return Ok(());
            }
            let error = std::io::Error::last_os_error();
            if error.kind() != std::io::ErrorKind::Interrupted {
                return Err(error);
            }
        }
    }

    /// All of it nothing.
    fn none<T: Copy>() -> T {
        // SAFETY: only used for the plain structures of numbers above.
        unsafe { std::mem::zeroed() }
    }

    fn opened(path: &str) -> std::io::Result<std::fs::File> {
        use std::os::unix::fs::OpenOptionsExt;
        std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
            .open(path)
    }

    fn why(error: std::io::Error) -> String {
        match error.kind() {
            std::io::ErrorKind::PermissionDenied => {
                "You may not use the camera (the group `video` may)".to_string()
            }
            std::io::ErrorKind::ResourceBusy => "Another program has the camera".to_string(),
            _ => format!("The camera cannot be used: {error}"),
        }
    }

    pub fn cameras() -> Result<Vec<Known>, String> {
        let mut all = Vec::new();
        let mut refused = None;
        for number in 0..64 {
            let path = format!("/dev/video{number}");
            let file = match opened(&path) {
                Ok(file) => file,
                Err(error) => {
                    if error.kind() == std::io::ErrorKind::PermissionDenied {
                        refused = Some(why(error));
                    }
                    continue;
                }
            };
            let mut can: Capability = none();
            if ask(&file, 2, 0, &mut can).is_err() {
                continue;
            }
            // (A camera often has a second device, for what is said of
            // its pictures.)
            if can.device & CAN_CAPTURE != 0 && can.device & CAN_STREAM != 0 {
                let end = can.card.iter().position(|byte| *byte == 0);
                let name = String::from_utf8_lossy(&can.card[..end.unwrap_or(32)]);
                all.push((path, name.trim().to_string()));
            }
        }
        match refused {
            Some(why) if all.is_empty() => Err(why),
            _ => Ok(all),
        }
    }

    /// The camera's memory with a picture in it, given back when dropped.
    struct Room(*mut libc::c_void, usize);

    impl Drop for Room {
        fn drop(&mut self) {
            // SAFETY: mapped by `mapped`, and dropped once.
            unsafe { libc::munmap(self.0, self.1) };
        }
    }

    fn mapped(file: &std::fs::File, filled: &Filled) -> std::io::Result<Room> {
        let length = filled.length as usize;
        // SAFETY: the system has said where it lies and how long it is.
        let at = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                length,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                file.as_raw_fd(),
                filled.offset.offset as libc::off_t,
            )
        };
        match at == libc::MAP_FAILED {
            true => Err(std::io::Error::last_os_error()),
            false => Ok(Room(at, length)),
        }
    }

    /// The pictures as the camera can give them, of the kinds read here.
    /// (Small ones first asked for: not all cameras send the large ones
    /// of the plain kind fast enough.)
    fn agreed(file: &std::fs::File) -> std::io::Result<Option<Picture>> {
        for (kind, width, height) in [(MJPG, WIDEST, 720), (YUYV, 640, 480)] {
            let mut format: Format = none();
            format.kind = CAPTURE;
            format.of.picture = Picture {
                width,
                height,
                format: kind,
                field: ANY_FIELD,
                ..none()
            };
            match ask(file, 3, 5, &mut format) {
                Ok(()) => {}
                Err(error) if error.raw_os_error() == Some(libc::EINVAL) => continue,
                Err(error) => return Err(error),
            }
            // SAFETY: any bytes are numbers, and the system has written it.
            let picture = unsafe { format.of.picture };
            if matches!(picture.format, MJPG | JPEG | YUYV) {
                return Ok(Some(picture));
            }
        }
        Ok(None)
    }

    pub fn film(
        path: &str,
        ends: &dyn Fn() -> bool,
        give: &mut dyn FnMut(Frame),
    ) -> Result<(), String> {
        let file = opened(path).map_err(why)?;
        let picture = agreed(&file).map_err(why)?;
        let picture = picture.ok_or("The camera's pictures are of a kind that is not read")?;
        let mut request = Request {
            count: 4,
            kind: CAPTURE,
            memory: MAPPED,
            ..none()
        };
        ask(&file, 3, 8, &mut request).map_err(why)?;
        let mut rooms = Vec::new();
        for index in 0..request.count {
            let mut filled = Filled {
                index,
                kind: CAPTURE,
                memory: MAPPED,
                ..none()
            };
            ask(&file, 3, 9, &mut filled).map_err(why)?;
            rooms.push(mapped(&file, &filled).map_err(why)?);
            ask(&file, 3, 15, &mut filled).map_err(why)?;
        }
        let mut kind = CAPTURE as libc::c_int;
        ask(&file, 1, 18, &mut kind).map_err(why)?;
        let filmed = pictures(&file, &rooms, &picture, ends, give);
        let _ = ask(&file, 1, 19, &mut kind);
        filmed
    }

    fn pictures(
        file: &std::fs::File,
        rooms: &[Room],
        picture: &Picture,
        ends: &dyn Fn() -> bool,
        give: &mut dyn FnMut(Frame),
    ) -> Result<(), String> {
        let mut last = Instant::now();
        while !ends() {
            if last.elapsed() > PATIENCE {
                return Err("The camera gives no picture".to_string());
            }
            let mut ready = libc::pollfd {
                fd: file.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            // SAFETY: one structure, as is said.
            if unsafe { libc::poll(&mut ready, 1, 100) } <= 0 {
                continue;
            }
            let mut filled = Filled {
                kind: CAPTURE,
                memory: MAPPED,
                ..none()
            };
            match ask(file, 3, 17, &mut filled) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    // (The driver has no picture yet: the next one, in a frame at most.)
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                }
                // (Pulled out, for one.)
                Err(error) => return Err(why(error)),
            }
            if let Some(room) = rooms.get(filled.index as usize) {
                let length = (filled.used as usize).min(room.1);
                // SAFETY: the picture is this program's until it is handed
                // back below, and the room is at least so long.
                let bytes = unsafe { std::slice::from_raw_parts(room.0.cast::<u8>(), length) };
                let (width, height) = (picture.width, picture.height);
                let frame = match picture.format {
                    YUYV => of_yuyv(bytes, width, height, picture.line as usize),
                    _ => image::load_from_memory_with_format(bytes, image::ImageFormat::Jpeg)
                        .ok()
                        .map(|read| read.to_rgba8())
                        .map(|read| Frame {
                            width: read.width(),
                            height: read.height(),
                            rgba: Arc::new(read.into_raw()),
                        }),
                };
                // (The first ones are often not whole.)
                if let Some(frame) = frame {
                    last = Instant::now();
                    give(frame);
                }
            }
            ask(file, 3, 15, &mut filled).map_err(why)?;
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        #[cfg(target_pointer_width = "64")]
        fn the_calls_have_the_numbers_of_the_systems_header() {
            assert_eq!(call::<Capability>(2, 0), 0x8068_5600);
            assert_eq!(call::<Format>(3, 5), 0xc0d0_5605);
            assert_eq!(call::<Request>(3, 8), 0xc014_5608);
            assert_eq!(call::<Filled>(3, 9), 0xc058_5609);
            assert_eq!(call::<Filled>(3, 15), 0xc058_560f);
            assert_eq!(call::<Filled>(3, 17), 0xc058_5611);
            assert_eq!(call::<libc::c_int>(1, 18), 0x4004_5612);
            assert_eq!(call::<libc::c_int>(1, 19), 0x4004_5613);
        }
    }
}

#[cfg(target_os = "macos")]
mod system {
    use super::*;

    pub fn cameras() -> Result<Vec<Known>, String> {
        Err("The camera is not shown here on macOS".to_string())
    }

    pub fn film(_: &str, _: &dyn Fn() -> bool, _: &mut dyn FnMut(Frame)) -> Result<(), String> {
        cameras().map(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A code drawn as large dots, as a camera would see it.
    fn held_up(says: &str) -> Frame {
        let code = qrcode::QrCode::new(says).unwrap();
        let (dots, wide) = (code.to_colors(), code.width());
        let side = (wide + 8) * 6;
        let mut rgba = Vec::new();
        for y in 0..side {
            for x in 0..side {
                let at = |of: usize| (of / 6).checked_sub(4).filter(|of| *of < wide);
                let dark = at(x).zip(at(y));
                let dark = dark.is_some_and(|(x, y)| dots[y * wide + x] == qrcode::Color::Dark);
                let light = if dark { 20 } else { 235 };
                rgba.extend([light, light, light, 255]);
            }
        }
        Frame {
            width: side as u32,
            height: side as u32,
            rgba: Arc::new(rgba),
        }
    }

    #[test]
    fn a_code_that_is_held_up_is_read_and_a_photo_kept() {
        let frame = held_up("https://example.com/a");
        assert_eq!(code_in(&frame).as_deref(), Some("https://example.com/a"));
        let folder = std::env::temp_dir().join(format!("gevrek-photo-{}", std::process::id()));
        let first = save(&frame, &folder, "now").unwrap();
        let second = save(&frame, &folder, "now").unwrap();
        assert_ne!(first, second);
        let read = image::open(&first).unwrap().to_rgba8();
        assert_eq!(read.into_raw(), *frame.rgba);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_camera_nobody_looks_at_goes_off() {
        let shared = |ago| Shared {
            stop: AtomicBool::new(false),
            looked: Mutex::new(Instant::now().checked_sub(ago).unwrap()),
            wanted: Mutex::default(),
            seen: Mutex::default(),
        };
        assert!(!shared(Duration::ZERO).stops());
        assert!(shared(UNSEEN + Duration::from_millis(1)).stops());
    }

    /// The names alone: no camera is switched on.
    #[test]
    #[ignore = "asks the system for its cameras"]
    fn the_cameras_are_listed() {
        println!("{:?}", system::cameras());
    }

    #[test]
    #[ignore = "switches the first camera on for a moment"]
    fn a_real_camera_gives_pictures() {
        let camera = Camera::on("");
        let begun = Instant::now();
        while camera.seen().count < 10 {
            let seen = camera.seen();
            assert_eq!(seen.why, None);
            assert!(begun.elapsed() < PATIENCE, "{:?}", seen.names);
            std::thread::sleep(Duration::from_millis(20));
        }
        let frame = camera.seen().frame.unwrap();
        println!("{} x {}, {:?}", frame.width, frame.height, begun.elapsed());
        // (Not black all over.)
        assert!(frame.rgba.iter().step_by(4).any(|red| *red > 30));
    }

    #[test]
    fn the_camera_that_is_named_is_meant() {
        let names = ["Integrated Camera".to_string(), "Logi C920".to_string()];
        assert_eq!(meant(&names, ""), 0);
        assert_eq!(meant(&names, "logi"), 1);
        assert_eq!(meant(&names, "another"), 0);
    }

    #[test]
    fn a_camera_goes_before_what_only_takes_a_picture_in() {
        let known = |id: &str, name: &str| (id.to_string(), name.to_string());
        let mut all = [
            known(r"\\?\DeckLink#AVStream#5", "Blackmagic WDM Capture"),
            known(r"\\?\USB#VID_345F", "USB3 Video"),
            known(r"\\?\ROOT#MEDIA#0001", "NDI Webcam Video 1"),
            known(r"\\?\USB#VID_046D", "c922 Pro Stream Webcam"),
        ];
        all.sort_by_key(|one| std::cmp::Reverse(likely(one)));
        assert_eq!(all[0].1, "c922 Pro Stream Webcam");
        assert_eq!(all[1].1, "USB3 Video");
        let loops = known("/dev/video0", "OBS Virtual Camera");
        assert!(likely(&loops) < likely(&known("/dev/video2", "Integrated Camera")));
    }

    #[test]
    fn a_camera_films_as_large_as_is_needed() {
        assert_eq!(best(&[(640, 480), (1920, 1080), (1280, 720)]), Some(2));
        assert_eq!(best(&[(3840, 2160), (1920, 1080)]), Some(1));
        assert_eq!(best(&[]), None);
    }

    #[test]
    fn dots_that_share_their_colour_are_told_apart() {
        // White and black, then red; the line is longer than the picture.
        let bytes = [235, 128, 16, 128, 0, 0, 81, 90, 81, 240, 0, 0];
        let frame = of_yuyv(&bytes, 2, 2, 6).unwrap();
        assert_eq!(frame.rgba[..8], [255, 255, 255, 255, 0, 0, 0, 255]);
        let red = &frame.rgba[8..11];
        assert!(red[0] > 250 && red[1] < 5 && red[2] < 5, "{red:?}");
        // (Cut off on the way.)
        assert_eq!(of_yuyv(&bytes[..9], 2, 2, 6), None);
    }
}
