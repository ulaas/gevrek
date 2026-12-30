//! Look at a remote desktop from the command line, to try and to measure
//! the server:
//!
//! ```text
//! GEVREK_REMOTE_PASSWORD=… cargo run --release -p gevrek-remote --example look_remote -- \
//!     127.0.0.1:5900 quality=8 watch=3 png=seen.png
//! ```
//!
//! What it does is done in turn: `watch=<seconds>`, `png=<file>`,
//! `point=<x>,<y>`, `press=<button>`, `key=<keysym>`, `code=<scan code>`,
//! `type=<text>`, `copy=<text>`, `settle` (until nothing comes, 3 s at the most). Before
//! those: `old` (not encrypted), `quality=<0..9>`, `zrle`, `raw`.
//! `windows` lists the windows instead, and `name=gevrek-window:<number>`
//! looks at one of them.

#[cfg(any(windows, target_os = "linux"))]
#[path = "../tests/viewer/mod.rs"]
mod viewer;

#[cfg(not(any(windows, target_os = "linux")))]
fn main() {}

#[cfg(any(windows, target_os = "linux"))]
fn main() -> anyhow::Result<()> {
    use anyhow::Context;
    use std::time::{Duration, Instant};
    use viewer::*;

    let mut arguments: Vec<String> = std::env::args().skip(1).collect();
    anyhow::ensure!(!arguments.is_empty(), "which address?");
    let address = arguments.remove(0);
    let password = std::env::var("GEVREK_REMOTE_PASSWORD").context("GEVREK_REMOTE_PASSWORD")?;
    let has = |name: &str| arguments.iter().any(|argument| argument == name);
    let how = if has("old") {
        SignIn::Old
    } else {
        SignIn::Encrypted
    };
    let mut can = vec![if has("raw") {
        RAW
    } else if has("zrle") {
        ZRLE
    } else {
        TIGHT
    }];
    can.extend([
        COPY,
        DESKTOP_SIZE,
        SCREENS,
        CURSOR_ALPHA,
        KEY_CODES,
        DESKTOP_NAME,
        FENCE,
        CONTINUOUS,
        POINTER_PLACE,
        CLIPBOARD,
    ]);
    for argument in &arguments {
        if let Some(quality) = argument.strip_prefix("quality=") {
            can.push(QUALITY_0 + quality.parse::<i32>()?);
        }
    }
    if has("windows") {
        println!("{:?}", Windows::connect(&address, &password)?.hear()?);
        return Ok(());
    }
    let name = arguments
        .iter()
        .find_map(|argument| argument.strip_prefix("name="));
    let mut viewer = match name {
        Some(name) => Viewer::connect_as(&address, name, &password)?,
        None => Viewer::connect(&address, &password, how)?,
    };
    println!("{}: {}x{}", viewer.name, viewer.width, viewer.height);
    viewer.can(&can)?;
    let began = Instant::now();
    viewer.ask(false)?;
    viewer.until("the first picture", |viewer, _| viewer.drawn > 0)?;
    println!("the first picture after {:?}", began.elapsed());
    viewer.continuous(true)?;
    println!("displays: {:?}", viewer.screens);
    for argument in &arguments {
        let (what, value) = argument.split_once('=').unwrap_or((argument, ""));
        let two = || -> anyhow::Result<(u16, u16)> {
            let (x, y) = value.split_once(',').context("two numbers")?;
            Ok((x.parse()?, y.parse()?))
        };
        match what {
            "watch" => {
                let (updates, received, drawn) = (viewer.updates, viewer.received(), viewer.drawn);
                let decoding = viewer.decoding;
                let began = Instant::now();
                let time = Duration::from_secs_f64(value.parse()?);
                while let Some(left) = time.checked_sub(began.elapsed()) {
                    match viewer.next(left)? {
                        Some(Event::Text(text)) => println!("clipboard: {text}"),
                        Some(Event::Clipboard(message)) => {
                            if message == gevrek_remote::clipboard::has() {
                                viewer.clipboard(&gevrek_remote::clipboard::ask())?;
                            } else if let Some(gevrek_remote::clipboard::Said::Text(text)) =
                                gevrek_remote::clipboard::read(&message[8..])
                            {
                                println!("clipboard: {text}");
                            }
                        }
                        _ => {}
                    }
                }
                let seconds = began.elapsed().as_secs_f64();
                println!(
                    "{:.1} pictures/s, {:.1} Mbit/s, {:.1} megapixels/s ({:.0} % of the time decoding)",
                    (viewer.updates - updates) as f64 / seconds,
                    (viewer.received() - received) as f64 * 8e-6 / seconds,
                    (viewer.drawn - drawn) as f64 * 1e-6 / seconds,
                    (viewer.decoding - decoding).as_secs_f64() * 100.0 / seconds,
                );
                println!("pointer: {:?}", viewer.pointer);
            }
            "settle" => {
                let began = Instant::now();
                while began.elapsed() < Duration::from_secs(3)
                    && viewer.next(Duration::from_millis(900))?.is_some()
                {}
            }
            "png" => {
                let bytes = viewer
                    .pixels
                    .iter()
                    .flat_map(|pixel| pixel.to_be_bytes()[1..].to_vec())
                    .collect();
                let (width, height) = (viewer.width as u32, viewer.height as u32);
                image::RgbImage::from_raw(width, height, bytes)
                    .context("a picture")?
                    .save(value)?;
            }
            "point" => {
                let (x, y) = two()?;
                viewer.point(x, y, 0)?;
                viewer.pointer = Some((x, y));
            }
            "press" => {
                let (x, y) = viewer.pointer.unwrap_or_default();
                viewer.point(x, y, 1 << value.parse::<u8>()?)?;
                viewer.watch(Duration::from_millis(30))?;
                viewer.point(x, y, 0)?;
            }
            "key" | "code" => {
                let number = u32::from_str_radix(value.trim_start_matches("0x"), 16)?;
                for down in [true, false] {
                    if what == "key" {
                        viewer.key(number, down)?;
                    } else {
                        viewer.key_code(0, number, down)?;
                    }
                }
            }
            "type" => {
                for letter in value.chars() {
                    let sym = match letter as u32 {
                        latin @ ..=0xff => latin,
                        other => 0x100_0000 + other,
                    };
                    viewer.key(sym, true)?;
                    viewer.key(sym, false)?;
                }
            }
            "copy" => viewer.copy(value)?,
            _ => {}
        }
    }
    Ok(())
}
