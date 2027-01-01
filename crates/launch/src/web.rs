//! What is asked of other machines: what money is worth, the weather, what
//! a word means, a share's price.
//!
//! Nothing is asked but for what is typed after a word of its own
//! (`weather oslo`, `define serene`, `$AAPL`), and the rates, which are the
//! same for everybody and carry nothing that was typed. The network is left
//! to the system's own `curl`, as gevrek's update does.

use crate::text::address_encoded;
use crate::Answer;
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;
use std::process::{Command, Stdio};

/// The most an answer may have, in bytes, and the seconds it may take.
const MOST: &str = "4000000";
const SECONDS: &str = "12";

fn curl() -> Command {
    // (Windows' own, by its place: not whatever the PATH finds first.)
    if cfg!(windows) {
        if let Some(root) = std::env::var_os("SystemRoot") {
            let file = Path::new(&root).join("System32").join("curl.exe");
            if file.exists() {
                return Command::new(file);
            }
        }
    }
    Command::new("curl")
}

fn get(address: &str) -> Result<Value, String> {
    serde_json::from_slice(&bytes_of(address)?)
        .map_err(|_| "The answer could not be read".to_string())
}

/// A calendar at an address, as it is written there.
pub fn calendar(address: &str) -> Result<String, String> {
    // (`webcal://` is what calendars call `https://`.)
    let address = match address.trim().strip_prefix("webcal://") {
        Some(rest) => format!("https://{rest}"),
        None => address.trim().to_string(),
    };
    let bytes = bytes_of(&address)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// How fast the connection is, down and up, in millions of bits a second:
/// twenty-five megabytes are fetched from Cloudflare and ten sent there,
/// each for ten seconds at most.
pub fn speed() -> Result<(f64, f64), String> {
    let run = |arguments: &[&str], sent: &[u8]| {
        let mut command = curl();
        command
            .args(["--silent", "--proto", "=https", "--tlsv1.2"])
            .args(["--max-time", "10", "--user-agent", "gevrek"])
            .args(["--output", if cfg!(windows) { "NUL" } else { "/dev/null" }])
            .args(arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = crate::quiet(&mut command)
            .spawn()
            .map_err(|error| format!("curl did not start: {error}"))?;
        if let Some(mut to) = child.stdin.take() {
            // (It may end before it took everything: its time was up.)
            let _ = std::io::Write::write_all(&mut to, sent);
        }
        let output = child
            .wait_with_output()
            .map_err(|error| error.to_string())?;
        // (28: the time was up, which is as good a measure.)
        if !matches!(output.status.code(), Some(0 | 28)) {
            return Err("There is no connection".to_string());
        }
        let said = String::from_utf8_lossy(&output.stdout);
        let bytes: f64 = said
            .trim()
            .replace(',', ".")
            .parse()
            .map_err(|_| "It could not be measured".to_string())?;
        Ok(bytes * 8.0 / 1_000_000.0)
    };
    let down = run(
        &[
            "--write-out",
            "%{speed_download}",
            "https://speed.cloudflare.com/__down?bytes=25000000",
        ],
        &[],
    )?;
    let up = run(
        &[
            "--write-out",
            "%{speed_upload}",
            "--data-binary",
            "@-",
            "https://speed.cloudflare.com/__up",
        ],
        &vec![0; 10_000_000],
    )?;
    Ok((down, up))
}

/// A text as curl reads one in its own file of options.
fn in_marks(text: &str) -> String {
    let mut out = String::from("\"");
    for letter in text.chars() {
        match letter {
            '"' | '\\' => out.extend(['\\', letter]),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

/// What curl is told for an extension's question, for its standard input: a
/// key among the headers is not to be seen in the list of what runs.
fn told_to_fetch(
    address: &str,
    method: &str,
    headers: &[(String, String)],
    body: Option<&str>,
) -> Result<String, String> {
    if !matches!(method, "GET" | "POST" | "PUT" | "PATCH" | "DELETE") {
        return Err(format!("{method:?} is no way to ask"));
    }
    let mut told = format!("url = {}\nrequest = {method}\n", in_marks(address));
    for (name, value) in headers {
        let is_name = !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_".contains(c));
        // (Where a question goes is said by its address alone.)
        let is_way = ["host", "content-length", "transfer-encoding", "connection"]
            .iter()
            .any(|way| name.eq_ignore_ascii_case(way));
        if !is_name || is_way || value.contains(|c: char| c.is_control()) {
            return Err(format!("the header {name:?} cannot be sent"));
        }
        told += &format!("header = {}\n", in_marks(&format!("{name}: {value}")));
    }
    if let Some(body) = body {
        if body.len() > 256 << 10 || body.contains('\0') {
            return Err("that cannot be sent: it is too long, or no text".to_string());
        }
        told += &format!("data-raw = {}\n", in_marks(body));
    }
    Ok(told)
}

/// Ask a machine for an extension: the answer's number and its text. It is
/// not followed elsewhere: where it may ask was agreed to.
pub(crate) fn fetch(
    address: &str,
    method: &str,
    headers: &[(String, String)],
    body: Option<&str>,
    longest: std::time::Duration,
) -> Result<(u16, String), String> {
    let told = told_to_fetch(address, method, headers, body)?;
    let seconds = longest.as_secs().clamp(1, 12).to_string();
    let mut command = curl();
    command
        // (First: nothing of the person's own options for curl counts.)
        .args(["--disable", "--silent", "--show-error", "--globoff"])
        .args(["--proto", "=https", "--tlsv1.2", "--max-redirs", "0"])
        .args(["--max-time", &seconds, "--max-filesize", MOST])
        .args(["--user-agent", "gevrek", "--write-out", "\n%{http_code}"])
        .args(["--config", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = crate::quiet(&mut command)
        .spawn()
        .map_err(|error| format!("curl did not start: {error}"))?;
    if let Some(mut to) = child.stdin.take() {
        // (It may end before it read everything, and says why itself.)
        let _ = std::io::Write::write_all(&mut to, told.as_bytes());
    }
    let output = child
        .wait_with_output()
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(match output.status.code() {
            Some(6 | 7) => "There is no connection".to_string(),
            Some(28) => "It took too long".to_string(),
            code => format!("It could not be fetched (curl {})", code.unwrap_or(-1)),
        });
    }
    let said = String::from_utf8_lossy(&output.stdout);
    let (text, number) = said.rsplit_once('\n').unwrap_or(("", &said));
    let number = number.trim().parse().map_err(|_| "It gave no number")?;
    Ok((number, text.to_string()))
}

fn bytes_of(address: &str) -> Result<Vec<u8>, String> {
    let mut command = curl();
    command
        .args(["--silent", "--show-error", "--fail", "--location"])
        .args(["--proto", "=https", "--proto-redir", "=https", "--tlsv1.2"])
        .args(["--max-time", SECONDS, "--max-filesize", MOST])
        .args(["--user-agent", "gevrek", "--url", address])
        .stdin(Stdio::null());
    let output = crate::quiet(&mut command)
        .output()
        .map_err(|error| format!("curl did not start: {error}"))?;
    if !output.status.success() {
        // (22: the page answered with an error; 6 and 7: nobody did.)
        return Err(match output.status.code() {
            Some(22) => "Nothing was found".to_string(),
            Some(6 | 7) => "There is no connection".to_string(),
            _ => crate::text::one_line(&String::from_utf8_lossy(&output.stderr)),
        });
    }
    Ok(output.stdout)
}

/// A moving picture that was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gif {
    pub title: String,
    /// Where it is, in a size for a chat.
    pub address: String,
    /// A small one, fetched into a file.
    pub small: std::path::PathBuf,
}

/// A moving picture as a service tells of it: its title, a name for its
/// file, its address, and that of a small one.
type Told = (String, String, String, String);

/// An address of a service's own, and of nobody else.
fn own_address(address: &str, service: &str) -> Option<String> {
    let host = address.strip_prefix("https://")?.split('/').next()?;
    let own = host == service
        || host
            .strip_suffix(service)
            .is_some_and(|before| before.ends_with('.'));
    (own && !address.contains(char::is_whitespace)).then(|| address.to_string())
}

/// Whether a file can be called this.
fn is_name(slug: &str) -> bool {
    let fits = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    !slug.is_empty() && slug.len() <= 200 && slug.chars().all(fits)
}

/// What KLIPY answers. What is an advertisement is left out, and what is
/// not its own.
fn gifs_in(answer: &Value) -> Vec<Told> {
    let all = answer["data"]["data"].as_array().into_iter().flatten();
    all.filter(|one| one["type"] != "ad")
        .filter_map(|one| {
            let of = |sizes: &[&str]| {
                sizes.iter().find_map(|size| {
                    own_address(one["file"][*size]["gif"]["url"].as_str()?, "klipy.com")
                })
            };
            let slug = one["slug"].as_str().filter(|slug| is_name(slug))?;
            let title = one["title"].as_str().filter(|title| !title.is_empty());
            Some((
                crate::text::one_line(title.unwrap_or(slug)),
                slug.to_string(),
                of(&["md", "sm", "hd", "xs"])?,
                of(&["xs", "sm", "md"])?,
            ))
        })
        .collect()
}

/// What GIPHY answers, by the same rules.
fn giphys_in(answer: &Value) -> Vec<Told> {
    let all = answer["data"].as_array().into_iter().flatten();
    all.filter_map(|one| {
        let of = |sizes: &[&str]| {
            sizes.iter().find_map(|size| {
                let address = one["images"][*size]["url"].as_str()?;
                // (What comes after the `?` only tells who asked.)
                let address = address.split('?').next()?;
                own_address(address, "giphy.com")
            })
        };
        let name = one["id"].as_str().filter(|id| is_name(id))?;
        let title = one["title"].as_str().filter(|title| !title.is_empty());
        Some((
            crate::text::one_line(title.unwrap_or("A moving picture")),
            format!("giphy-{name}"),
            of(&["downsized", "fixed_height", "original"])?,
            of(&["fixed_width_small", "fixed_width", "downsized"])?,
        ))
    })
    .collect()
}

/// The person's own keys for the services; an empty one is not asked.
#[derive(Debug, Clone, Default)]
pub struct Keys {
    pub klipy: String,
    pub giphy: String,
}

/// Moving pictures for some words, with the person's own keys; the small
/// ones are put into `folder`.
pub fn gifs(keys: &Keys, words: &str, folder: &Path) -> Result<Vec<Gif>, String> {
    let asked = |key: &str, service: &str, address: String, read: fn(&Value) -> Vec<Told>| {
        let is_key = |c: char| c.is_ascii_alphanumeric() || "-_".contains(c);
        if !key.chars().all(is_key) {
            return Err(format!("This is no key of {service}'s"));
        }
        // (What curl says of an address would show the key.)
        let answer = get(&address).map_err(|why| why.replace(key, "\u{2026}"))?;
        Ok(read(&answer))
    };
    let encoded = crate::text::address_encoded(words);
    let mut all = Vec::new();
    let klipy = keys.klipy.trim();
    if !klipy.is_empty() {
        let what = if words.is_empty() {
            "trending?".to_string()
        } else {
            format!("search?q={encoded}&")
        };
        let address = format!(
            "https://api.klipy.com/api/v1/{klipy}/gifs/{what}page=1&per_page=24&content_filter=medium&format_filter=gif"
        );
        all.push(asked(klipy, "KLIPY", address, gifs_in));
    }
    let giphy = keys.giphy.trim();
    if !giphy.is_empty() {
        let what = if words.is_empty() {
            "trending?".to_string()
        } else {
            format!("search?q={encoded}&")
        };
        let address =
            format!("https://api.giphy.com/v1/gifs/{what}api_key={giphy}&limit=24&rating=pg-13");
        all.push(asked(giphy, "GIPHY", address, giphys_in));
    }
    let found = in_turn(all)?;
    std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    // (Those of other days go: this is no library.)
    for old in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let age = old.metadata().and_then(|data| data.modified()).ok();
        let age = age.and_then(|at| at.elapsed().ok()).unwrap_or_default();
        let ours = old.path().extension().is_some_and(|end| end == "gif");
        if ours && age > std::time::Duration::from_secs(86_400) {
            let _ = std::fs::remove_file(old.path());
        }
    }
    let mut gifs = Vec::new();
    for some in found.chunks(8) {
        let fetched = std::thread::scope(|all| {
            let each: Vec<_> = some
                .iter()
                .map(|(title, slug, address, small)| {
                    all.spawn(move || {
                        let file = folder.join(format!("{slug}.gif"));
                        if !file.exists() {
                            std::fs::write(&file, bytes_of(small).ok()?).ok()?;
                        }
                        Some(Gif {
                            title: title.clone(),
                            address: address.clone(),
                            small: file,
                        })
                    })
                })
                .collect();
            let each = each.into_iter().filter_map(|one| one.join().ok().flatten());
            each.collect::<Vec<_>>()
        });
        gifs.extend(fetched);
    }
    if gifs.is_empty() {
        return Err("Nothing was found".to_string());
    }
    Ok(gifs)
}

/// What several services found, one of each in turn. Where one of them
/// failed the others are taken; where all did, why the first did.
fn in_turn(all: Vec<Result<Vec<Told>, String>>) -> Result<Vec<Told>, String> {
    let mut lists = Vec::new();
    let mut why = None;
    for one in all {
        match one {
            Ok(found) => lists.push(found.into_iter()),
            Err(error) => why = why.or(Some(error)),
        }
    }
    if lists.is_empty() {
        return Err(why.unwrap_or_else(|| "No service is asked".to_string()));
    }
    let mut found = Vec::new();
    loop {
        let before = found.len();
        found.extend(lists.iter_mut().filter_map(Iterator::next));
        if found.len() == before {
            return Ok(found);
        }
    }
}

/// What one dollar is in every other money, crypto among them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Rates(HashMap<String, f64>);

/// How old the rates may be, in seconds.
const RATES_LAST: u64 = 3600;

fn rates_in(answer: &Value) -> Rates {
    // (One service writes numbers, the other texts.)
    let rates = answer["data"]["rates"]
        .as_object()
        .or(answer["rates"].as_object());
    Rates(
        rates
            .into_iter()
            .flatten()
            .filter_map(|(code, rate)| {
                let rate = rate.as_f64().or_else(|| rate.as_str()?.parse().ok())?;
                (rate.is_finite() && rate > 0.0).then(|| (code.to_uppercase(), rate))
            })
            .collect(),
    )
}

/// The rates, from the file they are kept in while it is new. Older ones
/// are used where nobody answers.
pub fn rates(file: &Path) -> Result<Rates, String> {
    let kept = || {
        let text = std::fs::read_to_string(file).ok()?;
        Some(rates_in(&serde_json::from_str(&text).ok()?)).filter(|rates| !rates.0.is_empty())
    };
    let age = std::fs::metadata(file)
        .and_then(|facts| facts.modified())
        .ok()
        .and_then(|at| at.elapsed().ok())
        .map(|age| age.as_secs());
    if age.is_some_and(|age| age < RATES_LAST) {
        if let Some(rates) = kept() {
            return Ok(rates);
        }
    }
    let asked = get("https://api.coinbase.com/v2/exchange-rates?currency=USD")
        .or_else(|_| get("https://open.er-api.com/v6/latest/USD"));
    match asked {
        Ok(answer) if !rates_in(&answer).0.is_empty() => {
            if let Some(folder) = file.parent() {
                let _ = std::fs::create_dir_all(folder);
            }
            if let Err(error) = std::fs::write(file, answer.to_string()) {
                log::debug!("the rates are not kept: {error}");
            }
            Ok(rates_in(&answer))
        }
        Ok(_) => kept().ok_or_else(|| "The rates could not be read".to_string()),
        Err(error) => kept().ok_or(error),
    }
}

const SIGNS: &[(&str, &str)] = &[
    ("us$", "USD"),
    ("a$", "AUD"),
    ("c$", "CAD"),
    ("r$", "BRL"),
    ("$", "USD"),
    ("\u{20ac}", "EUR"),
    ("\u{a3}", "GBP"),
    ("\u{a5}", "JPY"),
    ("\u{20ba}", "TRY"),
    ("\u{20b9}", "INR"),
    ("\u{20a9}", "KRW"),
    ("\u{20bd}", "RUB"),
    ("\u{20b4}", "UAH"),
    ("\u{20bf}", "BTC"),
];
const MONEYS: &[(&str, &str)] = &[
    ("dollar", "USD"),
    ("dollars", "USD"),
    ("euro", "EUR"),
    ("euros", "EUR"),
    ("pound", "GBP"),
    ("pounds", "GBP"),
    ("yen", "JPY"),
    ("lira", "TRY"),
    ("rupee", "INR"),
    ("rupees", "INR"),
    ("franc", "CHF"),
    ("francs", "CHF"),
    ("yuan", "CNY"),
    ("bitcoin", "BTC"),
    ("ether", "ETH"),
    ("ethereum", "ETH"),
    ("solana", "SOL"),
    ("dogecoin", "DOGE"),
];
/// Moneys whose codes people type for nothing else.
const KNOWN: &[&str] = &[
    "usd", "eur", "gbp", "jpy", "try", "inr", "chf", "cny", "aud", "cad", "nzd", "sek", "nok",
    "dkk", "pln", "czk", "huf", "ron", "brl", "mxn", "krw", "sgd", "hkd", "zar", "ils", "aed",
    "sar", "uah", "rub", "thb", "idr", "php", "btc", "eth", "sol", "doge", "xrp", "ada", "ltc",
];

fn money(said: &str) -> Option<&'static str> {
    let said = said.trim();
    SIGNS
        .iter()
        .chain(MONEYS)
        .find(|(name, _)| *name == said)
        .map(|(_, code)| *code)
        .or_else(|| KNOWN.iter().find(|code| **code == said).copied())
}

/// `100 usd to eur`, `€50 in try`, `1 btc`: how much, of what, in what.
pub fn exchange(typed: &str) -> Option<(f64, String, String)> {
    let text = typed.trim().to_lowercase();
    let (amount, wanted) = [" to ", " in ", " as "]
        .iter()
        .find_map(|word| text.split_once(word))
        .map_or((text.as_str(), None), |(amount, wanted)| {
            (amount, Some(wanted))
        });
    let number = |text: &str| {
        let text = text.trim();
        let (text, times) = match text.strip_suffix('k') {
            Some(text) => (text, 1e3),
            None => text
                .strip_suffix('m')
                .map_or((text, 1.0), |text| (text, 1e6)),
        };
        let digits = text.starts_with(|letter: char| letter.is_ascii_digit());
        let value: f64 = digits.then(|| text.replace(',', "").parse().ok())??;
        Some(value * times)
    };
    let amount = amount.trim();
    let (value, from) = SIGNS
        .iter()
        .find_map(|(sign, code)| Some((number(amount.strip_prefix(sign)?)?, *code)))
        .or_else(|| {
            let at = amount.rfind(|letter: char| letter.is_ascii_digit())? + 1;
            // (`10k usd`: the letter after the number is the number's.)
            let at = match amount[at..].chars().next() {
                Some('k' | 'm') if amount[at + 1..].starts_with(' ') => at + 1,
                _ => at,
            };
            Some((number(&amount[..at])?, money(&amount[at..])?))
        })?;
    let from = from.to_uppercase();
    let to = match wanted {
        Some(wanted) => money(wanted)?.to_uppercase(),
        None if from == "USD" => "EUR".to_string(),
        None => "USD".to_string(),
    };
    (from != to).then_some((value, from, to))
}

pub fn exchanged(rates: &Rates, value: f64, from: &str, to: &str) -> Option<Answer> {
    let rate = |code: &str| {
        if code == "USD" {
            return Some(1.0);
        }
        rates.0.get(code).copied()
    };
    let one = rate(to)? / rate(from)?;
    let shown = |value: f64| match value.abs() {
        size if size >= 1.0 || size == 0.0 => format!("{value:.2}"),
        size => {
            let places = (3 - size.log10().floor() as i32).clamp(2, 12) as usize;
            let text = format!("{value:.places$}");
            text.trim_end_matches('0').trim_end_matches('.').to_string()
        }
    };
    Some(Answer::new(
        format!("{} {to}", shown(value * one)),
        format!("{value} {from}  \u{b7}  1 {from} = {} {to}", shown(one)),
    ))
}

/// The World Meteorological Organization's numbers, in words.
fn sky(code: u64) -> &'static str {
    match code {
        0 => "Clear",
        1 => "Mostly clear",
        2 => "Partly cloudy",
        3 => "Cloudy",
        45 | 48 => "Fog",
        51..=57 => "Drizzle",
        61..=67 => "Rain",
        71..=77 => "Snow",
        80..=82 => "Showers",
        85 | 86 => "Snow showers",
        95..=99 => "Thunderstorm",
        _ => "?",
    }
}

fn forecast_in(place: &str, answer: &Value) -> Option<Vec<Answer>> {
    let now = &answer["current"];
    let mut lines = vec![Answer::new(
        format!(
            "{:.0}\u{b0}C, {}",
            now["temperature_2m"].as_f64()?,
            sky(now["weather_code"].as_u64()?)
        ),
        format!(
            "{place} now  \u{b7}  feels like {:.0}\u{b0}, wind {:.0} km/h, humidity {:.0}%",
            now["apparent_temperature"].as_f64()?,
            now["wind_speed_10m"].as_f64()?,
            now["relative_humidity_2m"].as_f64()?
        ),
    )];
    let daily = &answer["daily"];
    for (at, day) in daily["time"].as_array()?.iter().enumerate() {
        let date: jiff::civil::Date = day.as_str()?.parse().ok()?;
        lines.push(Answer::new(
            format!(
                "{:.0}\u{b0} / {:.0}\u{b0}, {}",
                daily["temperature_2m_max"][at].as_f64()?,
                daily["temperature_2m_min"][at].as_f64()?,
                sky(daily["weather_code"][at].as_u64()?)
            ),
            if at == 0 {
                "Today".to_string()
            } else {
                date.strftime("%A, %-d %B").to_string()
            },
        ));
    }
    Some(lines)
}

/// The weather in a place, now and on the days that come.
pub fn weather(place: &str) -> Result<Vec<Answer>, String> {
    let found = get(&format!(
        "https://geocoding-api.open-meteo.com/v1/search?count=1&name={}",
        address_encoded(place)
    ))?;
    let town = &found["results"][0];
    let (Some(north), Some(east)) = (town["latitude"].as_f64(), town["longitude"].as_f64()) else {
        return Err(format!("No place is called {place}"));
    };
    let name = [&town["name"], &town["country"]]
        .iter()
        .filter_map(|part| part.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let answer = get(&format!(
        "https://api.open-meteo.com/v1/forecast?latitude={north}&longitude={east}\
         &current=temperature_2m,apparent_temperature,relative_humidity_2m,weather_code,wind_speed_10m\
         &daily=weather_code,temperature_2m_max,temperature_2m_min&timezone=auto&forecast_days=7"
    ))?;
    forecast_in(&name, &answer).ok_or_else(|| "The forecast could not be read".to_string())
}

/// A page's text without its marks.
fn unmarked(html: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for letter in html.chars() {
        match letter {
            '<' => inside = true,
            '>' if inside => inside = false,
            _ if !inside => out.push(letter),
            _ => {}
        }
    }
    for (name, sign) in [
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&#39;", "'"),
        ("&nbsp;", " "),
        ("&amp;", "&"),
    ] {
        out = out.replace(name, sign);
    }
    crate::text::one_line(&out)
}

fn meanings_in(answer: &Value) -> Vec<Answer> {
    answer["en"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|part| {
            let kind = part["partOfSpeech"].as_str().unwrap_or("").to_string();
            part["definitions"]
                .as_array()
                .into_iter()
                .flatten()
                .take(6)
                .filter_map(move |one| {
                    let text = unmarked(one["definition"].as_str()?);
                    let example = one["examples"][0].as_str().map(unmarked);
                    (!text.is_empty()).then(|| {
                        Answer::new(
                            text,
                            example.map_or(kind.clone(), |example| {
                                format!("{kind}  \u{b7}  {example}")
                            }),
                        )
                    })
                })
        })
        .take(24)
        .collect()
}

/// What a word means, from Wiktionary.
pub fn meanings(word: &str) -> Result<Vec<Answer>, String> {
    let answer = get(&format!(
        "https://en.wiktionary.org/api/rest_v1/page/definition/{}",
        address_encoded(&word.trim().to_lowercase())
    ))?;
    let found = meanings_in(&answer);
    if found.is_empty() {
        return Err(format!("Wiktionary has no English word {word}"));
    }
    Ok(found)
}

/// `$AAPL`, `stock brk-b`: a share, by the letters it is traded as.
pub fn share(typed: &str) -> Option<String> {
    let typed = typed.trim();
    let name = match typed.strip_prefix('$') {
        // (`$50` is money.)
        Some(name) if name.starts_with(|letter: char| letter.is_ascii_alphabetic()) => name,
        Some(_) => return None,
        None => typed.strip_prefix("stock ")?.trim(),
    };
    let fits = |byte: u8| byte.is_ascii_alphanumeric() || b".-^=".contains(&byte);
    ((1..=12).contains(&name.len()) && name.bytes().all(fits)).then(|| name.to_uppercase())
}

fn price_in(answer: &Value) -> Option<Answer> {
    let facts = &answer["chart"]["result"][0]["meta"];
    let price = facts["regularMarketPrice"].as_f64()?;
    let money = facts["currency"].as_str().unwrap_or("");
    let name = facts["longName"].as_str().or(facts["symbol"].as_str())?;
    let change = facts["chartPreviousClose"]
        .as_f64()
        .filter(|before| *before > 0.0)
        .map_or(String::new(), |before| {
            format!(
                "  \u{b7}  {:+.2}% since the last close",
                (price / before - 1.0) * 100.0
            )
        });
    Some(Answer::new(
        format!("{price:.2} {money}"),
        format!("{name}{change}"),
    ))
}

pub fn price(share: &str) -> Result<Vec<Answer>, String> {
    let answer = get(&format!(
        "https://query1.finance.yahoo.com/v8/finance/chart/{}?range=1d&interval=1d",
        address_encoded(share)
    ))?;
    price_in(&answer)
        .map(|answer| vec![answer])
        .ok_or_else(|| format!("Nothing is traded as {share}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_an_extension_sends_stays_one_option_each() {
        let header = |name: &str, value: &str| vec![(name.to_string(), value.to_string())];
        let told = told_to_fetch(
            "https://a.org/\"x",
            "POST",
            &header("X-Key", "a\"b\\"),
            Some("one\ntwo\"\noutput = x"),
        );
        assert_eq!(
            told.expect("told"),
            "url = \"https://a.org/\\\"x\"\nrequest = POST\n\
             header = \"X-Key: a\\\"b\\\\\"\ndata-raw = \"one\\ntwo\\\"\\noutput = x\"\n"
        );
        for (method, headers, body) in [
            ("TRACE", Vec::new(), None),
            ("GET", header("Host", "b.org"), None),
            ("GET", header("X", "a\r\nHost: b.org"), None),
            ("GET", header("@file", ""), None),
            ("POST", Vec::new(), Some("a\0")),
        ] {
            assert!(told_to_fetch("https://a.org/", method, &headers, body).is_err());
        }
    }

    #[test]
    fn of_what_klipy_answers_only_its_own_pictures_are_taken() {
        let one = |kind: &str, slug: &str, address: &str| {
            serde_json::json!({"type": kind, "slug": slug, "title": "Happy  Cat",
                "file": {"sm": {"gif": {"url": address}}}})
        };
        let own = "https://static.klipy.com/a.gif";
        let answer = serde_json::json!({"data": {"data": [
            one("gif", "happy-cat", own),
            one("ad", "bought", own),
            one("gif", "../up", own),
            one("gif", "other", "https://klipy.com.example.org/a.gif"),
            one("gif", "plain", "http://static.klipy.com/a.gif"),
        ]}});
        let found = gifs_in(&answer);
        assert_eq!(found.len(), 1);
        assert_eq!(
            (found[0].1.as_str(), found[0].2.as_str()),
            ("happy-cat", own)
        );
        assert!(gifs_in(&Value::Null).is_empty());
        let keys = Keys {
            klipy: "a/b".to_string(),
            giphy: String::new(),
        };
        assert!(gifs(&keys, "x", Path::new("none")).is_err());
        assert!(gifs(&Keys::default(), "x", Path::new("none")).is_err());
    }

    #[test]
    fn giphys_pictures_are_read_by_the_same_rules_and_go_in_turn() {
        let one = |id: &str, address: &str| {
            serde_json::json!({"id": id, "title": "", "images": {
                "downsized": {"url": address}, "fixed_width_small": {"url": address}}})
        };
        let own = "https://media2.giphy.com/media/a/giphy.gif";
        let answer = serde_json::json!({"data": [
            one("a1", &format!("{own}?cid=7&rid=x")),
            one("../b", own),
            one("c1", "https://notgiphy.com/a.gif"),
            one("d1", "http://media.giphy.com/a.gif"),
        ]});
        let found = giphys_in(&answer);
        assert_eq!(found.len(), 1);
        assert_eq!(
            (found[0].1.as_str(), found[0].2.as_str()),
            ("giphy-a1", own)
        );
        assert!(giphys_in(&Value::Null).is_empty());

        let of = |name: &str| {
            (
                name.to_string(),
                String::new(),
                String::new(),
                String::new(),
            )
        };
        let names = |all: Vec<Told>| all.into_iter().map(|one| one.0).collect::<Vec<_>>();
        let two = vec![Ok(vec![of("a"), of("b"), of("c")]), Ok(vec![of("x")])];
        assert_eq!(names(in_turn(two).unwrap()), ["a", "x", "b", "c"]);
        let one = vec![Err("no".to_string()), Ok(vec![of("x")])];
        assert_eq!(names(in_turn(one).unwrap()), ["x"]);
        assert_eq!(in_turn(vec![Err("no".to_string())]), Err("no".to_string()));
    }
    use serde_json::json;

    #[test]
    fn money_is_read_as_people_write_it() {
        for (typed, value, from, to) in [
            ("100 usd to eur", 100.0, "USD", "EUR"),
            ("\u{20ac}50 in try", 50.0, "EUR", "TRY"),
            ("1,250.5 euros in dollars", 1250.5, "EUR", "USD"),
            ("10k usd in gbp", 10_000.0, "USD", "GBP"),
            ("$2m to yen", 2e6, "USD", "JPY"),
            ("1 btc", 1.0, "BTC", "USD"),
            ("50\u{20ac}", 50.0, "EUR", "USD"),
        ] {
            assert_eq!(
                exchange(typed),
                Some((value, from.into(), to.into())),
                "{typed}"
            );
        }
        for typed in [
            "100",
            "usd",
            "100 km to miles",
            "5 usd to usd",
            "try 2",
            "$AAPL",
            "1 pound cake",
            "k usd",
        ] {
            assert_eq!(exchange(typed), None, "{typed}");
        }
    }

    #[test]
    fn money_is_exchanged_by_the_rates_of_either_service() {
        let texts =
            rates_in(&json!({"data": {"rates": {"EUR": "0.5", "BTC": "0.00001", "BAD": "x"}}}));
        let numbers = rates_in(&json!({"rates": {"EUR": 0.5, "BTC": 0.00001, "BAD": 0}}));
        assert_eq!(texts, numbers);
        assert_eq!(
            exchanged(&texts, 3.0, "EUR", "USD").unwrap().text,
            "6.00 USD"
        );
        assert_eq!(
            exchanged(&texts, 1.0, "BTC", "EUR").unwrap().text,
            "50000.00 EUR"
        );
        assert_eq!(
            exchanged(&texts, 1.0, "USD", "BTC").unwrap().text,
            "0.00001 BTC"
        );
        assert_eq!(exchanged(&texts, 1.0, "USD", "XYZ"), None);
    }

    #[test]
    fn rates_that_are_new_are_read_from_their_file() {
        let file = std::env::temp_dir().join(format!("gevrek-rates-{}.json", std::process::id()));
        std::fs::write(&file, r#"{"rates": {"EUR": 0.25}}"#).unwrap();
        assert_eq!(rates(&file).unwrap().0["EUR"], 0.25);
        let _ = std::fs::remove_file(file);
    }

    #[test]
    fn the_answers_of_the_services_are_read() {
        let lines = forecast_in(
            "Oslo, Norway",
            &json!({
                "current": {"temperature_2m": -0.4, "apparent_temperature": -3.7, "relative_humidity_2m": 83, "weather_code": 71, "wind_speed_10m": 4.8},
                "daily": {"time": ["2027-01-01", "2027-01-02"], "weather_code": [3, 0], "temperature_2m_max": [7.1, 8.0], "temperature_2m_min": [-2.1, 1.0]}
            }),
        )
        .unwrap();
        assert_eq!(lines[0].text, "-0\u{b0}C, Snow");
        assert_eq!(lines[2].question, "Saturday, 2 January");
        let found = meanings_in(
            &json!({"en": [{"partOfSpeech": "Adjective", "definitions": [
                {"definition": "<a href=\"x\">Calm</a> &amp; quiet.", "examples": ["a <b>serene</b> lake"]},
                {"definition": ""}
            ]}]}),
        );
        assert_eq!(
            found,
            [Answer::new(
                "Calm & quiet.",
                "Adjective  \u{b7}  a serene lake"
            )]
        );
        let price = price_in(&json!({"chart": {"result": [{"meta": {"regularMarketPrice": 110.0, "chartPreviousClose": 100.0, "currency": "USD", "longName": "A Company"}}]}})).unwrap();
        assert_eq!(price.text, "110.00 USD");
        assert!(price.question.contains("+10.00%"), "{}", price.question);
        assert_eq!(price_in(&json!({"chart": {"result": null}})), None);
    }

    #[test]
    fn a_share_is_not_money() {
        assert_eq!(share("$aapl").as_deref(), Some("AAPL"));
        assert_eq!(share("stock brk-b").as_deref(), Some("BRK-B"));
        for typed in ["$50", "$", "aapl", "$a/b", "stock "] {
            assert_eq!(share(typed), None, "{typed}");
        }
    }

    /// Asks the services themselves:
    /// `cargo test -p gevrek-launch the_services_answer -- --ignored`.
    #[test]
    #[ignore = "needs the network"]
    fn the_services_answer() {
        let (down, up) = speed().unwrap();
        println!("{down:.0} Mbit/s down, {up:.0} up");
        assert!(down > 0.1 && up > 0.1);
        assert!(weather("Oslo").unwrap().len() > 5);
        assert!(!meanings("serene").unwrap().is_empty());
        assert!(!price("AAPL").unwrap().is_empty());
        let file =
            std::env::temp_dir().join(format!("gevrek-rates-new-{}.json", std::process::id()));
        let rates = rates(&file).unwrap();
        assert!(exchanged(&rates, 1.0, "EUR", "TRY").is_some());
        assert!(exchanged(&rates, 1.0, "BTC", "USD").is_some());
        let _ = std::fs::remove_file(file);
    }
}
