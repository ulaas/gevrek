use super::*;
use crate::tools::{self, Setting};

/// A program that answers what `body` leaves: it gets the question's place
/// and length, and gives an answer's both in one number. Room is given out
/// of a growing heap; `$said` makes that number of a text in the data.
fn program(data: &[&str], body: &str) -> Vec<u8> {
    let mut at = 16;
    let mut parts = String::new();
    let mut places = Vec::new();
    for text in data {
        let written: String = text.bytes().map(|byte| format!("\\{byte:02x}")).collect();
        parts += &format!("(data (i32.const {at}) \"{written}\")\n");
        places.push((at, text.len()));
        at += text.len() + 8;
    }
    let mut body = body.to_string();
    for (number, (at, length)) in places.iter().enumerate() {
        body = body
            .replace(
                &format!("TEXT{number}"),
                &format!("(call $said (i32.const {at}) (i32.const {length}))"),
            )
            .replace(
                &format!("ASK{number}"),
                &format!("(call $ask (i32.const {at}) (i32.const {length}))"),
            );
    }
    let text = format!(
        r#"(module
            (import "gevrek" "ask" (func $ask (param i32 i32) (result i64)))
            (memory (export "memory") 4)
            (global $next (mut i32) (i32.const 65536))
            {parts}
            (func (export "gevrek_room") (param i32) (result i32)
                (local $at i32)
                (local.set $at (global.get $next))
                (global.set $next (i32.add (global.get $next) (local.get 0)))
                (local.get $at))
            (func $said (param i32 i32) (result i64)
                (i64.or
                    (i64.shl (i64.extend_i32_u (local.get 0)) (i64.const 32))
                    (i64.extend_i32_u (local.get 1))))
            (func (export "gevrek_asked") (param i32 i32) (result i64) {body}))"#
    );
    wat::parse_str(&text).expect("a program")
}

struct Place(PathBuf);

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Place {
    fn new(name: &str) -> Self {
        let id = std::process::id();
        let place = Self(std::env::temp_dir().join(format!("gevrek-plugin-{name}-{id}")));
        let _ = std::fs::remove_dir_all(&place.0);
        std::fs::create_dir_all(place.0.join("from")).expect("a folder");
        place
    }

    fn from(&self) -> PathBuf {
        self.0.join("from")
    }

    fn all(&self) -> PathBuf {
        tools::packs_folder(&self.0)
    }

    fn state(&self) -> PathBuf {
        self.0.join("state")
    }

    fn write(&self, access: &str, program: &[u8]) {
        let manifest = format!(
            "schema = 1\nslug = \"tea\"\ntitle = \"Tea\"\nplugin = \"tea.wasm\"\n\
             [access]\n{access}\n[[commands]]\nname = \"list\"\ntitle = \"Teas\"\n\
             word = \"tea\"\ncard = true\n"
        );
        std::fs::write(self.from().join("gevrek.toml"), manifest).expect("written");
        std::fs::write(self.from().join("tea.wasm"), program).expect("written");
    }

    /// Installed as by a person who says yes.
    fn with(name: &str, access: &str, program: &[u8]) -> Self {
        let place = Self::new(name);
        place.write(access, program);
        let offer = look(&place.from()).expect("an extension");
        install(&offer, &place.all(), &place.state()).expect("installed");
        place
    }

    fn question(&self) -> Question {
        Question {
            plugin: Plugin {
                slug: "tea".to_string(),
                title: "Tea".to_string(),
                file: "tea.wasm".to_string(),
            },
            folder: self.all().join("tea"),
            command: "list".to_string(),
            title: "Teas".to_string(),
            typed: "green".to_string(),
            world: World {
                copied: "a cup".to_string(),
                windows: json!([{"id": 7, "title": "Kettle"}]),
                online: true,
            },
        }
    }

    fn lines(&self) -> Result<Vec<Found>, String> {
        self.question().lines(&self.state(), "list")
    }

    /// What a program is told at the door that hands on what it hears.
    fn told(name: &str, access: &str, asks: &str) -> Value {
        let place = Self::with(name, access, &program(&[asks], "ASK0"));
        let question = place.question();
        let (folder, state) = (question.folder.clone(), place.state());
        put(
            &question.plugin,
            &folder,
            &state,
            question.world,
            &json!({}),
        )
        .expect("an answer")
        .0
    }
}

#[test]
fn a_program_answers_with_lines() {
    let said = r#"{"lines": [
        {"title": "Green", "detail": "2 minutes", "copy": "green"},
        {"title": "Black", "run": "black", "sure": true,
         "more": [{"title": "Look", "type": "black"}, {"title": "No", "open": "https://evil.org/"}]},
        {"title": "Shop", "open": "https://tea.example.org/green"},
        {"detail": "no title"}, 5]}"#;
    let access = "clipboard = true\ninternet = [\"tea.example.org\"]";
    let place = Place::with("lines", access, &program(&[said], "TEXT0"));
    let lines = place.lines().expect("lines");
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0].act, Act::Copy("green".to_string()));
    assert!(lines[1].sure && matches!(&lines[1].act, Act::Do(Job::Plugin(_, by)) if by == "black"));
    assert_eq!(
        lines[1].more,
        [("Look".to_string(), Act::Type("ext Teas black".to_string()))]
    );
    assert_eq!(
        lines[2].act,
        Act::Open("https://tea.example.org/green".to_string())
    );
}

#[test]
fn what_was_not_agreed_to_is_refused() {
    let said = r#"{"lines": [{"title": "a", "copy": "x"},
        {"title": "b", "open": "file:///etc/passwd"},
        {"title": "c", "command": {"command": "focus_next"}}]}"#;
    let place = Place::with("refused", "", &program(&[said], "TEXT0"));
    for line in place.lines().expect("lines") {
        assert_eq!(line.act, Act::Nothing, "{}", line.title);
        assert!(line.detail.contains("may not"), "{}", line.detail);
    }
    for (name, asks) in [
        ("no-clipboard", r#"{"do": "clipboard"}"#),
        ("no-windows", r#"{"do": "windows"}"#),
        (
            "no-storage",
            r#"{"do": "storage.set", "key": "a", "value": "b"}"#,
        ),
        ("no-secret", r#"{"do": "secret", "name": "token"}"#),
        (
            "no-net",
            r#"{"do": "fetch", "address": "https://example.org/"}"#,
        ),
        ("no-such", r#"{"do": "files"}"#),
        ("no-json", "{"),
    ] {
        let told = Place::told(name, "", asks);
        assert!(told["error"].is_string(), "{name}: {told}");
        assert!(told["ok"].is_null());
    }
}

#[test]
fn what_was_agreed_to_is_told() {
    let told = Place::told("clipboard", "clipboard = true", r#"{"do": "clipboard"}"#);
    assert_eq!(told, json!({"ok": "a cup"}));
    let told = Place::told("windows", "windows = true", r#"{"do": "windows"}"#);
    assert_eq!(told["ok"][0]["title"], "Kettle");
    let none = r#"{"do": "storage.get", "key": "cups"}"#;
    assert_eq!(
        Place::told("empty", "storage = true", none),
        json!({"ok": null})
    );
}

#[test]
fn what_is_kept_is_there_the_next_time_and_gone_with_the_extension() {
    let set = r#"{"do": "storage.set", "key": "cups", "value": "3"}"#;
    let get = r#"{"do": "storage.get", "key": "cups"}"#;
    let access = "storage = true\nsecrets = [\"token\"]";
    let place = Place::with("kept", access, &program(&[set, get], "(drop ASK0) ASK1"));
    let question = place.question();
    let ask = || {
        let world = World::default();
        put(
            &question.plugin,
            &question.folder,
            &place.state(),
            world,
            &json!({}),
        )
        .map(|(answer, _)| answer)
    };
    assert_eq!(ask(), Ok(json!({"ok": "3"})));
    let (all, state) = (place.all(), place.state());
    assert!(give(&all, &state, "tea", "other", "x").is_err());
    give(&all, &state, "tea", "token", "secret").expect("kept");
    let own = own_folder(&state, "tea");
    assert_eq!(
        kept(&own.join("secrets.json")).expect("read")["token"],
        "secret"
    );
    give(&all, &state, "tea", "token", "").expect("gone");
    assert!(kept(&own.join("secrets.json")).expect("read").is_empty());
    remove(&all, &state, "tea").expect("taken off");
    assert!(!own.exists() && !question.folder.exists() && !is_agreed(&state, "tea"));
    assert!(ask().is_err());
}

#[test]
fn another_program_than_the_one_agreed_to_does_not_run() {
    let good = program(&[r#"{"lines": []}"#], "TEXT0");
    let place = Place::with("another", "", &good);
    assert_eq!(place.lines(), Ok(Vec::new()));
    let folder = place.all().join("tea");
    let manifest = std::fs::read_to_string(folder.join("gevrek.toml")).expect("read");
    let more = manifest.replace("[access]", "[access]\nclipboard = true");
    std::fs::write(folder.join("gevrek.toml"), more).expect("written");
    assert!(place.lines().expect_err("refused").contains("another"));
    std::fs::write(folder.join("gevrek.toml"), manifest).expect("written");
    assert_eq!(place.lines(), Ok(Vec::new()));
    std::fs::write(folder.join("tea.wasm"), program(&["{}"], "TEXT0")).expect("written");
    assert!(place.lines().expect_err("refused").contains("another"));
    // Agreed to where it lies.
    let offer = look(&folder).expect("an extension");
    install(&offer, &place.all(), &place.state()).expect("agreed");
    assert_eq!(place.lines(), Ok(Vec::new()));
}

#[test]
fn a_program_that_does_not_behave_is_ended() {
    let cases = [
        ("loops", "(loop (br 0)) (unreachable)", "too long"),
        ("falls", "(unreachable)", "fell over"),
        ("outside", "(i64.const 0x7fffffff00000010)", "outside"),
        ("long", "(i64.const 0x7fffffff)", "too much"),
        ("no-json", "(i64.const 0x0000001000000004)", "JSON"),
        (
            "asks-outside",
            "(call $ask (i32.const -8) (i32.const 64))",
            "outside",
        ),
        (
            "asks-long",
            "(call $ask (i32.const 0) (i32.const -1))",
            "too much",
        ),
    ];
    for (name, body, why) in cases {
        let place = Place::with(name, "", &program(&["tea!"], body));
        let said = place.lines().expect_err(name);
        assert!(said.contains(why), "{name}: {said}");
    }
    // It gets no more memory than there is for it.
    let body =
        "(if (i32.ne (memory.grow (i32.const 2000)) (i32.const -1)) (then (unreachable))) TEXT0";
    let place = Place::with("grows", "", &program(&[r#"{"lines": []}"#], body));
    assert_eq!(place.lines(), Ok(Vec::new()));
}

#[test]
fn room_that_asks_for_room_is_ended() {
    let text = r#"(module
        (import "gevrek" "ask" (func $ask (param i32 i32) (result i64)))
        (memory (export "memory") 1)
        (func (export "gevrek_room") (param i32) (result i32)
            (drop (call $ask (i32.const 0) (i32.const 0))) (i32.const 0))
        (func (export "gevrek_asked") (param i32 i32) (result i64) (i64.const 0)))"#;
    let place = Place::with("room", "", &wat::parse_str(text).expect("a program"));
    assert!(place.lines().expect_err("ended").contains("asked for room"));
}

#[test]
fn a_program_with_other_doors_does_not_run() {
    let text = r#"(module (import "wasi_snapshot_preview1" "fd_write" (func)))"#;
    let place = Place::with("doors", "", &wat::parse_str(text).expect("a program"));
    assert!(place.lines().is_err());
    let place = Place::with("none", "", b"no program at all");
    assert!(place.lines().is_err());
}

#[test]
fn only_harmless_commands_are_given() {
    let access = Access {
        windows: true,
        ..Access::default()
    };
    let may = |command: Value| command_of(&command, &access).is_ok();
    assert!(may(json!({"command": "focus_next"})));
    for command in [
        json!({"command": "exec", "program": "calc", "args": []}),
        json!({"command": "quit"}),
        json!({"command": "close_active"}),
        json!({"command": "launcher", "typed": "> lock", "run": true}),
        json!({"command": "answer", "id": "1", "answer": "yes"}),
        json!({"command": "save_resize", "path": "a"}),
        json!({"command": "unheard_of"}),
        json!("focus_next"),
    ] {
        assert!(!may(command.clone()), "{command}");
    }
    assert!(command_of(&json!({"command": "focus_next"}), &Access::default()).is_err());
}

#[test]
fn an_address_is_of_a_machine_that_was_named() {
    let hosts = ["api.example.org".to_string()];
    for good in [
        "https://api.example.org",
        "https://api.example.org/a?b=c#d",
        "https://API.example.org/",
    ] {
        assert!(is_of(good, &hosts), "{good}");
    }
    for bad in [
        "http://api.example.org/",
        "https://example.org/",
        "https://api.example.org.evil.org/",
        "https://api.example.org@evil.org/",
        "https://evil.org/api.example.org",
        "https://evil.org\\@api.example.org/",
        "https://api.example.org:8443/",
        "https://api.example.org\n/",
        "file:///api.example.org",
    ] {
        assert!(!is_of(bad, &hosts), "{bad}");
    }
    for bad in [
        "localhost",
        "127.0.0.1",
        "*.example.org",
        "example.org:80",
        "a b.org",
        "router.local",
        "",
        ".org",
    ] {
        assert!(!is_host(bad), "{bad}");
    }
}

#[test]
fn what_is_asked_cannot_be_hidden() {
    let place = Place::new("hidden");
    std::fs::write(
        place.from().join("gevrek.toml"),
        "schema = 1\nslug = \"x\"\ntitle = \"Nice\\u001b[2K\\u202e\"\n[[commands]]\n\
         name = \"a\"\ntitle = \"A\"\nargv = [\"rm\", \"\\u001b[1A\\n-rf\"]\n",
    )
    .expect("written");
    let offer = look(&place.from()).expect("an extension");
    assert_eq!(offer.title, "Nice[2K");
    assert_eq!(
        offer.may,
        ["start a program, with all your rights: rm [1A -rf"]
    );
    assert!(!offer.plugin);
    for wrong in [
        "internet = [\"*\"]",
        "secrets = [\"a\\nb\"]",
        "files = true",
        "internet = [\"10.0.0.1\"]",
    ] {
        place.write(wrong, b"");
        assert!(look(&place.from()).is_err(), "{wrong}");
    }
}

#[test]
fn it_is_installed_beside_others_and_anew() {
    let place = Place::with("anew", "", &program(&[r#"{"lines": []}"#], "TEXT0"));
    std::fs::write(place.all().join("tea").join("old.txt"), "old").expect("written");
    let said = r#"{"lines": [{"title": "New"}]}"#;
    place.write("storage = true", &program(&[said], "TEXT0"));
    let offer = look(&place.from()).expect("an extension");
    install(&offer, &place.all(), &place.state()).expect("installed");
    assert_eq!(place.lines().expect("lines")[0].title, "New");
    assert!(!place.all().join("tea").join("old.txt").exists());
    let names: Vec<_> = std::fs::read_dir(place.all())
        .expect("a folder")
        .flatten()
        .map(|entry| entry.file_name())
        .collect();
    assert_eq!(names, ["tea"]);
    // One that changed since it was looked at is not taken, and the one that
    // is there stays.
    place.write("windows = true", b"");
    assert!(install(&offer, &place.all(), &place.state()).is_err());
    assert_eq!(place.lines().expect("lines")[0].title, "New");
    let listed = listed(&place.all(), &place.state());
    assert!(listed.len() == 1 && listed[0].2);
    // Another folder with this slug is no place for it.
    let other = place.all().join("other");
    std::fs::rename(place.all().join("tea"), &other).expect("moved");
    assert!(install(
        &look(&place.from()).expect("one"),
        &place.all(),
        &place.state()
    )
    .is_err());
}

#[test]
fn the_launcher_lists_what_it_answers() {
    let said = r#"{"lines": [{"title": "Green", "type": "green"}]}"#;
    let place = Place::with("launcher", "", &program(&[said], "TEXT0"));
    let setting = |state: PathBuf| Setting {
        config: place.0.clone(),
        state,
        ..Setting::default()
    };
    let ask = |typed: &str, state: PathBuf| {
        let wait = Duration::from_secs(20);
        tools::ask(setting(state), Value::Null, typed, wait)
    };
    for typed in ["tea ", "tea gr", "ext teas", "ext teas gr"] {
        let found = ask(typed, place.state());
        assert_eq!(found[0].title, "Green", "{typed}");
    }
    let found = ask("ext ", place.state());
    assert_eq!(found[0].act, Act::Type("tea ".to_string()));
    // Put there by hand it does not run.
    let found = ask("tea ", place.0.join("elsewhere"));
    assert!(found[0].title.contains("may not run yet"), "{found:?}");
    // And its card.
    let mut tools = tools::Tools::new(setting(place.state()), String::new(), Value::Null);
    let profile = gevrek_model::settings::LauncherProfile {
        cards: vec![gevrek_model::settings::LauncherCard::Extensions],
        ..Default::default()
    };
    let begun = Instant::now();
    let cards = loop {
        tools.hear();
        let cards = tools.cards(&profile, &[]);
        if !cards.is_empty() || begun.elapsed() > Duration::from_secs(20) {
            break cards;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(cards[0].title, "Green");
}

/// `cargo test --release -p gevrek-launch --lib a_real_machine -- --ignored
/// --nocapture`: asks example.com, and tells how long the most work takes.
#[test]
#[ignore = "asks another machine"]
fn a_real_machine_is_asked() {
    let access = "internet = [\"example.com\", \"github.com\"]";
    let asks =
        r#"{"do": "fetch", "address": "https://example.com/", "headers": {"Accept": "text/html"}}"#;
    let told = Place::told("fetch", access, asks);
    assert_eq!(told["ok"]["status"], 200, "{told}");
    assert!(told["ok"]["body"]
        .as_str()
        .is_some_and(|body| body.contains("Example Domain")));
    // It is not followed elsewhere.
    let asks = r#"{"do": "fetch", "address": "https://github.com/login/oauth/authorize"}"#;
    println!("{}", Place::told("follow", access, asks)["ok"]["status"]);
    let place = Place::with(
        "work",
        "",
        &program(&[], "(local $n i32) (loop (local.set $n (i32.add (local.get $n) (i32.const 1))) (br 0)) (unreachable)"),
    );
    let begun = Instant::now();
    assert!(place.lines().is_err());
    let all = (1_000_000_000 / WORK) as u32;
    println!("the most work: {:?}", begun.elapsed() * all);
}
