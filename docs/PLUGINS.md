# Extensions with a program of their own

An extension of the launcher is a folder with a `gevrek.toml`. Its commands
open an address or start a program (see "Extensions" in
[GUIDE.md](GUIDE.md)), or they are answered by a program that the extension
brings along: a WebAssembly file, which runs inside gevrek and is shut in. It
has no files, no network, no clock and no other program. What it can reach
goes through gevrek, and only as far as the person agreed to.

`docs/extension` is a whole one, in Rust:

```sh
cd docs/extension
rustup target add wasm32-unknown-unknown
cargo build --release --target wasm32-unknown-unknown
cp target/wasm32-unknown-unknown/release/tally.wasm tally
gevrek ext install tally
```

Then `tally coffee` in the launcher counts coffee. (`ext install` copies the
whole folder, so the sources lie beside it, not in it.)

## The commands

| | |
|---|---|
| `gevrek ext install <folder>` | Shows what the extension asks for, asks whether to install it, and copies it. `--yes` agrees without the question |
| `gevrek ext list` | What is there, what each may do, and whether it runs (`--json`) |
| `gevrek ext remove <slug>` | Deletes its folder and all it kept |
| `gevrek ext secret <slug> <name>` | Reads a key or a password for it from the standard input; an empty line takes it away |

The person agrees to one `gevrek.toml` and one program. When either is
another, the extension does not run until `gevrek ext install` was asked again
with its folder, which can be the one it lies in. That is also so for a folder
that was put among the extensions by hand.

## gevrek.toml

```toml
schema = 1
slug = "issues"                   # a-z, 0-9, _ and -
title = "Issues"
plugin = "issues.wasm"            # beside this file

[access]                          # each is left out where it is not needed
storage = true
secrets = ["token"]
internet = ["api.example.org"]
clipboard = true
windows = true

[[commands]]
name = "mine"
title = "My issues"
word = "issues"                   # typed first: "issues crash"
card = true                       # one line under the empty field
```

A command with a `url` or an `argv` is what it is in any other extension. One
with neither is answered by the program. It is found by its title, by its
`word` and by `ext My issues`; a word that one of gevrek's tools has goes to
the tool. The cards are shown where the launcher's `cards` have
`"extensions"`.

| Access | What it allows |
|---|---|
| `storage` | To keep texts under names, up to a megabyte |
| `secrets` | To read what the person gave it under these names |
| `internet` | To ask these machines, each by its whole name, over `https` on the usual port; and to have their pages opened |
| `clipboard` | To read the text copied last, and to have a text copied |
| `windows` | To see the windows with their titles, and to have them focused, moved and arranged |

## The program

It imports one function at the most and exports three things:

| | |
|---|---|
| import `gevrek.ask(at: i32, length: i32) -> i64` | Asks for something: see "The door" |
| export `memory` | |
| export `gevrek_room(length: i32) -> i32` | A place for so many bytes, which gevrek writes then |
| export `gevrek_asked(at: i32, length: i32) -> i64` | A question: where it lies. Gives where the answer lies |

Every text is JSON in UTF-8. A number of 64 bits is a place in its upper half
and a length in its lower. `gevrek_room` must not call `gevrek.ask`.

Each question is put to the program begun anew: nothing stays in its memory
from one to the next. It may take 64 MB of memory and about a second of
work, ask at the door 500 times and for a page 8 times, and nothing is
given to it after 30 seconds. A text may be 5 MB long.

### Questions

```json
{"version": 1, "ask": "list", "command": "mine", "typed": "crash"}
```

`ask` is

- `list`: what was typed after the command, once the typing rests;
- `card`: one line for the card, when the launcher opens;
- `run`: a line with `run` was chosen; `chosen` has what it said there.

An answer to `list` and `card`:

```json
{"lines": [
  {"title": "Crash at start", "detail": "#12", "open": "https://api.example.org/12",
   "more": [{"title": "Close it", "run": "close 12"}]}
]}
```

A line has a `title`, and may have a `detail`, `sure` (it is chosen twice),
`more` (up to eight other things to do, each with a title) and one of these:

| | |
|---|---|
| `"copy": "text"` | The text is copied (`clipboard`) |
| `"open": "https://…"` | The page is opened (`internet`) |
| `"type": "text"` | The command is asked anew with this text |
| `"command": {"command": "focus_next"}` | A command for the windows (`windows`) |
| `"run": "text"` | The program is asked `run` |

An answer to `run` has a `say`, which is shown as a notification under the
extension's name, or a `copy` or a `command` as above, or nothing (`{}`). Any
answer can be `{"error": "why"}`.

The commands are those of `gevrek dispatch`, as JSON, that focus, move, size
and arrange windows and workspaces. None that starts a program, closes a
window, ends gevrek or touches a file is carried out.

### The door

What is asked is an object with `do`; what comes back is `{"ok": …}` or
`{"error": "why"}`.

| `do` | With | Gives |
|---|---|---|
| `storage.get` | `key` | The text, or null |
| `storage.set` | `key`, `value` | |
| `storage.remove` | `key` | |
| `storage.keys` | | The names |
| `secret` | `name` | The text, or null while the person gave none |
| `clipboard` | | The text copied last |
| `windows` | | Of each `id`, `program`, `title`, `workspace` and `focused` |
| `fetch` | `address`; `method`, `headers` (names with texts) and `body` (a text) where wanted | `status` and `body`. It is not followed elsewhere: an answer of 302 is given as it is |
| `now` | | The time here, with its zone |
| `log` | `text` | A line in gevrek's log, where that has small things in it |
