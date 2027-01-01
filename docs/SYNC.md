# The same settings on several machines

gevrek keeps what you write and what it notes down in different folders. The
first can go into a repository of your settings; the second never leaves the
machine. gevrek sends neither anywhere itself.

On macOS all three are under `~/Library`; `gevrek config-path` says where.

| Folder | Linux | Windows | Into a repository? |
| --- | --- | --- | --- |
| Settings | `~/.config/gevrek` | `%APPDATA%\gevrek` | Yes, but see below |
| State | `~/.local/state/gevrek` | `%LOCALAPPDATA%\gevrek\state` | **Never** |
| Cache | `~/.cache/gevrek` | `%LOCALAPPDATA%\gevrek\cache` | **Never** |

`gevrek config-path` prints where the settings are. `GEVREK_CONFIG_DIR`,
`GEVREK_STATE_DIR` and `GEVREK_CACHE_DIR` name other folders; they have to be
set for every program of gevrek's.

## The settings folder

| What | Holds | Into a repository? |
| --- | --- | --- |
| `config.json` | Everything the studio sets | Yes, after a look (next section) |
| `studio-appearance` | How the studio itself looks | Yes |
| `emoji-combos.json` | Emoji kept under a name | Yes |
| `window-layouts.json` | Where windows stood, by their program and title | Titles can tell what you work on |
| `workflows/` | Workspaces to open again: programs, their arguments and folders | Arguments and folders are this machine's |
| `snippets.json` | Your snippets | A private one: signatures, addresses |
| `scripts/`, `extensions/` | Programs of yours | Yes, if none has a password written into it |
| `notes.md` | Your notes | A private one, or not at all |
| `kept-copies.json` | Texts that were copied and are kept | **No**: anything may be in it |
| `calendars/`, `contacts/` | Your days and the people you know | **No** |

To leave out what is not for it, in the repository's `.gitignore`:

```
kept-copies.json
notes.md
calendars/
contacts/
```

## What to look for in `config.json`

- `gifs_key` and `giphy_key` of the launcher are your own keys: leave them
  empty in a repository others can read.
- `calendars` of the launcher: the address of a private calendar opens it for
  whoever has the address.
- Displays are known by their names, and a display that is not there does no
  harm: one file can hold the displays of every machine.
- What belongs to one system only (`caps:hyper` on Linux, the taskbar on
  Windows) is left alone by the others. The studio says so beside it.
- Folders and programs are as on the machine they were written on: a
  wallpaper's picture, what is started with the session, what a key starts.
- The password of the remote desktop is not in it. It is in the state folder,
  and so are the machines you connected.

A file written by a newer gevrek is read by an older one, which keeps what it
does not know. So the machines need not be updated on the same day.

## Keeping it up

Put the folder into the repository, or keep the files there and have links in
their place. Where a file is a link, gevrek writes what it points to and the
link stays.

After the file came from elsewhere, `gevrek push <file>` has it checked and
used at once; otherwise it is read when gevrek starts next. Do not fetch a
new one while the studio has changes that are not applied: the one written
last stays. The version before is in the studio, under History.

## What never leaves the machine

The state folder has what was copied, what you started and how often, the
notifications, the sessions, the copies of earlier settings and the keys of
the remote desktop. It is of no use on another machine, and some of it opens
this one. The cache can be thrown away at any time; it holds small pictures,
rates of money and the words read from your pictures of the screen.
