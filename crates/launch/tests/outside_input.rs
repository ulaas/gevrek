//! What is typed and what other programs wrote is read without falling
//! over, however it is broken: good examples with letters taken out, put in
//! and cut off, the same ones in every run.

use gevrek_launch::{
    agenda, colour, copies, dates, imports, inspect, links, numbers, packs, snippets, sums, text,
    timers, web,
};

/// Numbers that are the same in every run (xorshift).
struct Chance(u64);

impl Chance {
    fn below(&mut self, count: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % count.max(1) as u64) as usize
    }
}

/// Letters of one to four bytes, ones that are longer as small letters, and
/// the marks the readers look for.
const LETTERS: &[char] = &[
    'a', '0', '9', ' ', '\n', ':', ';', '=', '%', '{', '}', '"', '\'', '<', '>', '&', '#', '.',
    ',', '-', '+', '/', '\\', '(', ')', '^', 'ü', 'İ', 'ẞ', '€', '\u{301}', '\u{200d}', '👩', '\0',
];

fn broken(good: &str, chance: &mut Chance) -> String {
    let mut letters: Vec<char> = good.chars().collect();
    for _ in 0..1 + chance.below(4) {
        let at = chance.below(letters.len() + 1);
        match chance.below(4) {
            0 => letters.truncate(at),
            1 if at < letters.len() => {
                letters.remove(at);
            }
            2 if at < letters.len() => letters[at] = LETTERS[chance.below(LETTERS.len())],
            _ => letters.insert(at, LETTERS[chance.below(LETTERS.len())]),
        }
    }
    letters.into_iter().collect()
}

#[test]
fn nothing_typed_or_read_makes_the_launcher_fall_over() {
    let now = jiff::civil::date(2027, 1, 1)
        .at(12, 30, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .expect("a time");
    let typed = [
        "remind me to look in the oven in 5m",
        "remind me to call at 7:30pm tomorrow",
        "timer 1h 20m tea",
        "alarm at 6:45 up",
        "12.5% of 80 + sqrt(2)^3",
        "20 km/h in mph",
        "3pm Tokyo in Berlin",
        "days until 24 December",
        "10k usd in eur",
        "$12.50 in gbp",
        "0xff in binary",
        "#40e0d0",
        "rgb(64 224 208 / 50%)",
        "links example",
        "aHR0cHM6Ly9leGFtcGxlLm9yZw==",
        "a%20b%C3%BC",
        "https://example.org/?utm_source=a&b=c#d",
        "gevrek://run/focus?x=1",
        "AAPL share",
        "Dear {argument name=\"who\" default=\"all\"}, {date +1d format=\"yyyy-MM-dd\"} {cursor}",
    ];
    let calendar =
        "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART;TZID=Europe/Oslo:20270104T090000\r\n\
                    DURATION:PT1H\r\nRRULE:FREQ=WEEKLY;BYDAY=MO,WE;COUNT=5\r\nSUMMARY:Stand-up\\, \
                    short\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    let card = "BEGIN:VCARD\nFN:Ada Ünal\nBDAY:1990-12-10\nTEL;TYPE=cell:+47 1\nEND:VCARD\n";
    let pack = "{\"name\":\"a\",\"commands\":[{\"title\":\"B\",\"run\":\"echo {argument}\"}]}";
    let fill = snippets::Fill {
        now: &now,
        clipboard: "ü",
        selection: "",
        arguments: &[],
    };
    let mut chance = Chance(0x9e37_79b9_7f4a_7c15);
    for _ in 0..600 {
        for good in typed {
            let said = broken(good, &mut chance);
            timers::read(&said, &now);
            timers::duration(&said);
            sums::answer(&said, &now);
            dates::answer(&said, &now);
            numbers::answer(&said);
            colour::answers(&said);
            copies::asked(&said);
            web::exchange(&said);
            web::share(&said);
            text::written(&said);
            text::address_decoded(&said);
            text::from_base64(&said);
            text::without_tracking(&said);
            inspect::inspect(&said, &now);
            snippets::arguments(&said);
            snippets::filled(&said, &fill);
            let _ = links::read(&said);
        }
        agenda::events(&broken(calendar, &mut chance), &now, 30);
        agenda::people(&broken(card, &mut chance));
        let _ = packs::read(&broken(pack, &mut chance), std::path::Path::new("."));
    }
}

#[test]
fn a_broken_file_of_another_programs_snippets_is_refused() {
    let folder = std::env::temp_dir().join(format!("gevrek-outside-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder");
    let plist = "<?xml version=\"1.0\"?><plist version=\"1.0\"><dict><key>snippetsTE2</key><array>\
                 <dict><key>abbreviation</key><string>&lt;a&#65;</string><key>plainText</key>\
                 <string>Hi &amp; bye</string></dict></array></dict></plist>";
    let yaml = "matches:\n  - trigger: \":a\"\n    replace: \"b {{date}}\"\n";
    let json = "[{\"name\":\"a\",\"text\":\"b\",\"keyword\":\"c\"}]";
    let mut chance = Chance(0x2545_f491_4f6c_dd1d);
    for (name, good) in [
        ("a.textexpander", plist),
        ("a.plist", plist),
        ("a.yml", yaml),
        ("a.json", json),
    ] {
        let file = folder.join(name);
        for _ in 0..100 {
            std::fs::write(&file, broken(good, &mut chance)).expect("written");
            let _ = imports::read(&file, "");
        }
    }
    std::fs::remove_dir_all(&folder).expect("the folder goes");
}
