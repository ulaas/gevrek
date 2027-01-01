//! Speech to text: what is said into the microphone is recorded, given to a
//! program of the person's own that writes down what it hears
//! (whisper.cpp's `whisper-cli`, or another), and what that wrote is typed
//! into the window in use. Nothing leaves the machine unless that program
//! sends it, and the recording is deleted once it was read.
//!
//! Recorded through the sound server on Linux and through the system's
//! own interface on Windows; macOS has dictation itself.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How it is recorded: what programs for speech want. One channel.
pub const RATE: u32 = 16_000;

/// The longest that is recorded: a key pressed once and forgotten.
pub const MOST: Duration = Duration::from_secs(300);

/// Shorter than this nothing was said.
const LEAST: usize = RATE as usize / 4;

/// As quiet as this (of 32767) is no speech.
const QUIET: u16 = 250;

/// How long the program may take.
const PATIENCE: Duration = Duration::from_secs(180);

/// What hears, as the settings have it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Hearing {
    /// The program and its words; `{file}`, `{model}` and `{language}` in
    /// them are filled in.
    pub command: Vec<String>,
    pub model: String,
    pub language: String,
    /// What is heard is told while one speaks (`Step::Heard`).
    pub live: bool,
}

/// How far it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// The microphone is heard from now on.
    Listening,
    /// What was heard until now, while it goes on.
    Heard(String),
    /// That is over, and it is being written down.
    Writing,
    /// It was typed. Nothing more is told.
    Typed,
    /// Nothing was said. Nothing more is told.
    Silence,
    /// It could not be typed: for the clipboard. Nothing more is told.
    Copy(String),
    /// Why it did not go. Nothing more is told.
    Failed(String),
}

impl Step {
    /// Whether nothing more is told after it.
    pub fn is_last(&self) -> bool {
        !matches!(self, Self::Listening | Self::Heard(_) | Self::Writing)
    }
}

/// A dictation that was begun.
pub struct Dictation {
    ended: Arc<AtomicBool>,
}

impl Dictation {
    /// Begin to listen, beside the caller. `tell` hears how it goes.
    pub fn start(hearing: Hearing, tell: impl Fn(Step) + Send + Sync + 'static) -> Self {
        let ended = Arc::new(AtomicBool::new(false));
        let over = ended.clone();
        let run = move || tell(listened(&hearing, &over, &tell).unwrap_or_else(Step::Failed));
        let begun = std::thread::Builder::new()
            .name("gevrek-dictation".to_string())
            .spawn(run);
        if let Err(error) = begun {
            log::warn!("nobody listens: {error}");
        }
        Self { ended }
    }

    /// Listen no longer. Tells whether it listened until now.
    pub fn end(&self) -> bool {
        !self.ended.swap(true, Ordering::Relaxed)
    }
}

impl Drop for Dictation {
    fn drop(&mut self) {
        self.end();
    }
}

/// Of a long recording only the end is heard while one speaks.
const LIVE: usize = RATE as usize * 25;

/// How much more has to be said before it is heard again.
const LIVE_STEP: usize = RATE as usize;

/// A program that needs longer than this for the little it is given is none
/// to ask while one speaks.
const LIVE_PATIENCE: Duration = Duration::from_secs(8);

/// Tell what is heard until now, again and again until it is over.
fn heard_meanwhile(
    hearing: &Hearing,
    samples: &Mutex<Vec<i16>>,
    over: &AtomicBool,
    tell: &impl Fn(Step),
) {
    let is_over = || over.load(Ordering::Relaxed);
    let (mut until, mut rest) = (0, Duration::ZERO);
    while !is_over() {
        // (The key that ends it is looked for as often as the recorder does.)
        std::thread::sleep(Duration::from_millis(50));
        rest = rest.saturating_sub(Duration::from_millis(50));
        let part = {
            let samples = samples.lock().unwrap_or_else(|error| error.into_inner());
            if !rest.is_zero() || samples.len() < until + LIVE_STEP {
                continue;
            }
            until = samples.len();
            samples[until.saturating_sub(LIVE)..].to_vec()
        };
        if !is_speech(&part) {
            continue;
        }
        let begun = Instant::now();
        match written(hearing, &part, &|| {
            is_over() || begun.elapsed() > LIVE_PATIENCE
        }) {
            _ if is_over() => {}
            Ok(text) if text.is_empty() => {}
            Ok(text) => tell(Step::Heard(text)),
            Err(why) => {
                // (What is wrong is told at the end, by the one that counts.)
                log::info!("nothing is shown while one speaks: {why}");
                return;
            }
        }
        // (Half of the time it rests: this is beside what one does.)
        rest = begun.elapsed();
    }
}

fn listened(
    hearing: &Hearing,
    over: &AtomicBool,
    tell: &(impl Fn(Step) + Sync),
) -> Result<Step, String> {
    // (What is missing is said before, not after one has spoken.)
    command_for(hearing, Path::new("speech.wav"))?;
    let begun = Instant::now();
    let samples = Mutex::default();
    let recorded = std::thread::scope(|threads| {
        if hearing.live {
            threads.spawn(|| heard_meanwhile(hearing, &samples, over, tell));
        }
        let recorded = recorder::record(
            || tell(Step::Listening),
            || over.load(Ordering::Relaxed) || begun.elapsed() >= MOST,
            &samples,
        );
        over.store(true, Ordering::Relaxed);
        recorded
    });
    recorded?;
    let samples = samples
        .into_inner()
        .unwrap_or_else(|error| error.into_inner());
    if !is_speech(&samples) {
        return Ok(Step::Silence);
    }
    tell(Step::Writing);
    let text = written(hearing, &samples, &|| false)?;
    if text.is_empty() {
        return Ok(Step::Silence);
    }
    Ok(match typed(&text) {
        true => Step::Typed,
        false => Step::Copy(text),
    })
}

/// Samples as the sound server and Windows hand them over.
#[cfg(any(windows, target_os = "linux"))]
fn samples_of(bytes: &[u8]) -> impl Iterator<Item = i16> + '_ {
    bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|two| i16::from_le_bytes(*two))
}

/// Whether there is anything in it to hear.
fn is_speech(samples: &[i16]) -> bool {
    samples.len() >= LEAST && samples.iter().any(|one| one.unsigned_abs() > QUIET)
}

/// The recording as a WAV file.
fn wav(samples: &[i16]) -> Vec<u8> {
    let size = (samples.len() * 2) as u32;
    let mut file = Vec::with_capacity(44 + size as usize);
    file.extend(b"RIFF");
    file.extend((36 + size).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend(16u32.to_le_bytes());
    file.extend(1u16.to_le_bytes()); // plain samples
    file.extend(1u16.to_le_bytes()); // one channel
    file.extend(RATE.to_le_bytes());
    file.extend((RATE * 2).to_le_bytes());
    file.extend(2u16.to_le_bytes());
    file.extend(16u16.to_le_bytes());
    file.extend(b"data");
    file.extend(size.to_le_bytes());
    for sample in samples {
        file.extend(sample.to_le_bytes());
    }
    file
}

/// The command line for a recording, or what is missing for it.
fn command_for(hearing: &Hearing, file: &Path) -> Result<Vec<String>, String> {
    let program = hearing.command.first().map_or("", |word| word.trim());
    if program.is_empty() {
        return Err("No program for speech is set".to_string());
    }
    let model = match hearing.model.trim().strip_prefix("~/") {
        Some(rest) => dirs::home_dir().unwrap_or_default().join(rest),
        None => PathBuf::from(hearing.model.trim()),
    };
    if hearing.command.iter().any(|word| word.contains("{model}")) && !model.is_file() {
        return Err(match hearing.model.trim() {
            "" => "No speech model is set".to_string(),
            named => format!("The speech model {named} is not there"),
        });
    }
    let language = match hearing.language.trim() {
        "" => "auto",
        language => language,
    };
    let fill = |word: &String| {
        word.replace("{file}", &file.to_string_lossy())
            .replace("{model}", &model.to_string_lossy())
            .replace("{language}", language)
    };
    Ok(hearing.command.iter().map(fill).collect())
}

/// A file only this user can read, gone with this.
struct Kept(PathBuf);

impl Kept {
    fn new(bytes: &[u8]) -> std::io::Result<Self> {
        let folder = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .filter(|folder| folder.is_dir())
            .unwrap_or_else(std::env::temp_dir);
        let mut random = [0; 8];
        getrandom::fill(&mut random).map_err(std::io::Error::other)?;
        let name = format!("gevrek-speech-{:016x}.wav", u64::from_le_bytes(random));
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let path = folder.join(name);
        let mut file = options.open(&path)?;
        let kept = Self(path);
        file.write_all(bytes)?;
        Ok(kept)
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_file(&self.0) {
            log::warn!("{} stays behind: {error}", self.0.display());
        }
    }
}

/// What the program hears in a recording. `enough`: it is not waited for
/// any longer.
fn written(
    hearing: &Hearing,
    samples: &[i16],
    enough: &dyn Fn() -> bool,
) -> Result<String, String> {
    let file = Kept::new(&wav(samples)).map_err(|error| format!("It cannot be kept: {error}"))?;
    let words = command_for(hearing, &file.0)?;
    let name = &words[0];
    let mut command = Command::new(name);
    command
        .args(&words[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // (No window for the tool: CREATE_NO_WINDOW.)
        command.creation_flags(0x0800_0000);
    }
    let mut child = command.spawn().map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound => format!("{name} is not installed"),
        _ => format!("{name} did not start: {error}"),
    })?;
    // (Both are read beside it: a full pipe would hold it up.)
    let read = |pipe: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut said = Vec::new();
            if let Some(pipe) = pipe {
                let _ = pipe.take(1 << 20).read_to_end(&mut said);
            }
            String::from_utf8_lossy(&said).into_owned()
        })
    };
    let said = read(child.stdout.take().map(|pipe| Box::new(pipe) as _));
    let complained = read(child.stderr.take().map(|pipe| Box::new(pipe) as _));
    let begun = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if begun.elapsed() < PATIENCE && !enough() => {
                // (A child is waited for with a limit only by looking.)
                std::thread::sleep(Duration::from_millis(30));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{name} took too long"));
            }
        }
    };
    if !status.success() {
        let complained = complained.join().unwrap_or_default();
        let last = complained
            .lines()
            .rev()
            .find(|line| !line.trim().is_empty());
        log::warn!("{name} ended with {status}: {complained}");
        return Err(match last {
            Some(last) => format!("{name}: {}", last.trim()),
            None => format!("{name} failed"),
        });
    }
    Ok(tidy(&said.join().unwrap_or_default()))
}

/// What the program wrote as one line of words: without the times before
/// its lines and its notes of what is no speech (`[BLANK_AUDIO]`,
/// `(music)`), and with nothing in it that would be a key of its own.
fn tidy(written: &str) -> String {
    let mut words: Vec<String> = Vec::new();
    for line in written.lines() {
        let mut line = line.trim();
        if let Some((_, rest)) = line
            .strip_prefix('[')
            .and_then(|rest| rest.split_once(']'))
            .filter(|(time, _)| time.contains("-->"))
        {
            line = rest.trim();
        }
        let note = |open, close| {
            line.strip_prefix(open)
                .and_then(|rest| rest.strip_suffix(close))
                .is_some_and(|inside| !inside.contains(open))
        };
        if note('[', ']') || note('(', ')') || note('*', '*') {
            continue;
        }
        let line: String = line
            .chars()
            .map(|letter| if letter.is_control() { ' ' } else { letter })
            .collect();
        words.extend(line.split_whitespace().map(str::to_string));
    }
    words.join(" ")
}

/// Type it into the window in use. `false`: that cannot be done here.
#[cfg(windows)]
fn typed(text: &str) -> bool {
    // (A modifier still held would make shortcuts of the letters.)
    for _ in 0..80 {
        if !crate::every_key::modifier_held() {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    crate::typing::put(0, text, 0);
    true
}

#[cfg(target_os = "linux")]
fn typed(text: &str) -> bool {
    crate::typing::put(0, text, 0)
}

#[cfg(not(any(windows, target_os = "linux")))]
fn typed(_: &str) -> bool {
    false
}

#[cfg(target_os = "linux")]
mod recorder {
    use super::RATE;
    use pulseaudio::protocol;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    /// Record from the default microphone into `samples` until `over`.
    pub fn record(
        begun: impl FnOnce(),
        over: impl Fn() -> bool,
        samples: &Mutex<Vec<i16>>,
    ) -> Result<(), String> {
        let why = |error: pulseaudio::ClientError| format!("The microphone is not heard: {error}");
        let client = pulseaudio::Client::from_env(c"gevrek").map_err(why)?;
        let heard: Arc<Mutex<Vec<u8>>> = Arc::default();
        let into = heard.clone();
        let mut props = protocol::Props::new();
        props.set(protocol::Prop::MediaName, c"Dictation");
        let wanted = protocol::RecordStreamParams {
            sample_spec: protocol::SampleSpec {
                format: protocol::SampleFormat::S16Le,
                channels: 1,
                sample_rate: RATE,
            },
            channel_map: protocol::ChannelMap::mono(),
            source_name: Some(protocol::DEFAULT_SOURCE.to_owned()),
            // (In pieces of a tenth of a second.)
            buffer_attr: protocol::stream::BufferAttr {
                fragment_size: RATE / 5,
                ..Default::default()
            },
            flags: protocol::stream::StreamFlags {
                adjust_latency: true,
                ..Default::default()
            },
            props,
            ..Default::default()
        };
        let keep = move |data: &[u8]| {
            into.lock()
                .unwrap_or_else(|error| error.into_inner())
                .extend_from_slice(data);
        };
        let stream = pollster::block_on(client.create_record_stream(wanted, keep)).map_err(why)?;
        begun();
        // (Only whole samples are taken over; half of one waits for its
        // other half.)
        let take = || {
            let mut heard = heard.lock().unwrap_or_else(|error| error.into_inner());
            let whole = heard.len() / 2 * 2;
            let mut samples = samples.lock().unwrap_or_else(|error| error.into_inner());
            samples.extend(super::samples_of(&heard[..whole]));
            heard.drain(..whole);
        };
        while !over() {
            // (Until the key is let go, which the caller looks for.)
            std::thread::sleep(Duration::from_millis(20));
            take();
        }
        // (The last word is still on its way.)
        std::thread::sleep(Duration::from_millis(150));
        let _ = pollster::block_on(stream.delete());
        take();
        Ok(())
    }
}

#[cfg(windows)]
mod recorder {
    use super::RATE;
    use std::sync::Mutex;
    use std::time::Duration;
    use windows::core::Result;
    use windows::Win32::Media::Audio::{
        eCapture, eConsole, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator,
        MMDeviceEnumerator, AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED,
        AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, WAVEFORMATEX,
        WAVE_FORMAT_PCM,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED,
    };

    /// Record from the default microphone into `samples` until `over`.
    pub fn record(
        begun: impl FnOnce(),
        over: impl Fn() -> bool,
        samples: &Mutex<Vec<i16>>,
    ) -> std::result::Result<(), String> {
        heard(begun, over, samples).map_err(|error| format!("The microphone is not heard: {error}"))
    }

    fn heard(
        begun: impl FnOnce(),
        over: impl Fn() -> bool,
        samples: &Mutex<Vec<i16>>,
    ) -> Result<()> {
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: 1,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * 2,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        // SAFETY: the calls of the system's interfaces, on a thread of this
        // module's own; what is read lies in the buffer the system gave for
        // as many samples as it says, and is copied before it goes back.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = devices.GetDefaultAudioEndpoint(eCapture, eConsole)?;
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            // (The system makes this of what the device gives; a buffer of
            // a second, in its own measure.)
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                10_000_000,
                0,
                &format,
                None,
            )?;
            let capture: IAudioCaptureClient = client.GetService()?;
            client.Start()?;
            begun();
            // (Once more after it is over: the last word is on its way.)
            loop {
                let last = over();
                std::thread::sleep(Duration::from_millis(if last { 100 } else { 20 }));
                while capture.GetNextPacketSize()? > 0 {
                    let (mut data, mut count, mut flags) = (std::ptr::null_mut(), 0, 0);
                    capture.GetBuffer(&mut data, &mut count, &mut flags, None, None)?;
                    let mut samples = samples.lock().unwrap_or_else(|error| error.into_inner());
                    if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                        let silent = samples.len() + count as usize;
                        samples.resize(silent, 0);
                    } else {
                        let given = std::slice::from_raw_parts(data, count as usize * 2);
                        samples.extend(super::samples_of(given));
                    }
                    capture.ReleaseBuffer(count)?;
                }
                if last {
                    break;
                }
            }
            client.Stop()?;
        }
        Ok(())
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod recorder {
    pub fn record(
        _: impl FnOnce(),
        _: impl Fn() -> bool,
        _: &std::sync::Mutex<Vec<i16>>,
    ) -> Result<(), String> {
        Err("macOS has dictation itself: press the microphone's key".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hearing(command: &[&str]) -> Hearing {
        Hearing {
            command: command.iter().map(|word| word.to_string()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn a_recording_is_a_file_programs_read_and_silence_is_none() {
        let file = wav(&[1, -2]);
        assert_eq!(file.len(), 48);
        assert_eq!(&file[..4], b"RIFF");
        assert_eq!(file[4..8], 40u32.to_le_bytes());
        assert_eq!(file[24..28], 16_000u32.to_le_bytes());
        assert_eq!(file[40..], [4, 0, 0, 0, 1, 0, 0xFE, 0xFF]);
        assert!(!is_speech(&[]) && !is_speech(&[9000; 100]), "too short");
        assert!(!is_speech(&[40; 16_000]), "too quiet");
        assert!(is_speech(&[i16::MIN; 16_000]));
    }

    #[test]
    fn what_was_written_is_one_line_without_times_and_notes() {
        let whisper = "\n[00:00:00.000 --> 00:00:02.000]   Hello, world.\n [BLANK_AUDIO]\n (music)\n And\tmore (of it).\n";
        assert_eq!(tidy(whisper), "Hello, world. And more (of it).");
        // No line that would end what was typed, and no keys of its own.
        assert_eq!(tidy("rm\r\nit\u{1b}[A now"), "rm it [A now");
        assert_eq!(tidy(" [BLANK_AUDIO] \n"), "");
        assert_eq!(tidy("[a] and [b]"), "[a] and [b]");
    }

    #[test]
    fn the_command_is_filled_in_and_says_what_is_missing() {
        let file = Path::new("x.wav");
        assert!(command_for(&hearing(&[]), file).is_err());
        let found = command_for(&hearing(&["hear", "-l", "{language}", "-f={file}"]), file);
        assert_eq!(found.unwrap(), ["hear", "-l", "auto", "-f=x.wav"]);
        let mut with = hearing(&["hear", "{model}"]);
        assert_eq!(
            command_for(&with, file).unwrap_err(),
            "No speech model is set"
        );
        with.model = "/no/such/model.bin".to_string();
        assert!(command_for(&with, file).unwrap_err().contains("not there"));
        with.model = std::env::current_exe()
            .unwrap()
            .to_string_lossy()
            .to_string();
        with.language = "tr".to_string();
        assert_eq!(command_for(&with, file).unwrap()[1], with.model);
    }

    #[test]
    fn what_is_heard_is_told_while_one_speaks_and_ends_with_the_key() {
        let echo: &[&str] = match cfg!(windows) {
            true => &["cmd", "/c", "echo so far"],
            false => &["sh", "-c", "echo so far"],
        };
        let (over, samples) = (AtomicBool::new(false), Mutex::new(vec![1000; 16_000]));
        let (told, heard) = std::sync::mpsc::channel();
        std::thread::scope(|threads| {
            let tell = |step| told.send(step).unwrap();
            let meanwhile = {
                let (over, samples) = (&over, &samples);
                threads.spawn(move || heard_meanwhile(&hearing(echo), samples, over, &tell))
            };
            let long = Duration::from_secs(60);
            assert_eq!(
                heard.recv_timeout(long),
                Ok(Step::Heard("so far".to_string()))
            );
            // Nothing more is said: nothing more is asked.
            assert!(heard.recv_timeout(Duration::from_millis(400)).is_err());
            samples.lock().unwrap().extend([1000; 16_000]);
            assert!(heard.recv_timeout(long).is_ok());
            over.store(true, Ordering::Relaxed);
            meanwhile.join().unwrap();
        });
        // One that is at work is not waited for once the key was pressed.
        let slow: &[&str] = match cfg!(windows) {
            true => &["ping", "-n", "60", "127.0.0.1"],
            false => &["sleep", "60"],
        };
        let begun = Instant::now();
        let why = written(&hearing(slow), &[1000; 16_000], &|| true);
        assert!(why.is_err() && begun.elapsed() < Duration::from_secs(30));
    }

    #[test]
    fn a_program_is_given_the_file_which_is_gone_after() {
        let samples = [1000; 16_000];
        // (Says the file's name: that is what it "hears".)
        let echo: &[&str] = match cfg!(windows) {
            true => &["cmd", "/c", "if exist {file} echo {file}"],
            false => &["sh", "-c", "test -s {file} && echo {file}"],
        };
        let heard = written(&hearing(echo), &samples, &|| false).unwrap();
        assert!(heard.ends_with(".wav"), "{heard:?}");
        assert!(!Path::new(&heard).exists(), "the recording stays behind");
        let fails: &[&str] = match cfg!(windows) {
            true => &["cmd", "/c", "echo no model>&2& exit 3"],
            false => &["sh", "-c", "echo no model >&2; exit 3"],
        };
        let why = written(&hearing(fails), &samples, &|| false).unwrap_err();
        assert!(why.ends_with(": no model"), "{why:?}");
        let why = written(&hearing(&["gevrek-no-such-program"]), &samples, &|| false).unwrap_err();
        assert!(why.ends_with("is not installed"), "{why:?}");
    }
}
