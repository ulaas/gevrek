# gevrek roadmap

Rewritten from scratch on 2026-12-09, at version 0.7.13 (commit
`bcd9b6e`), so that the work goes on from a Linux machine: first what is
built and has never been seen on a Linux desktop, then what to build next.

The roadmap before this one (2041 lines: every item of the passes since
2026-11-17 with its reasons, the faults found on the way, and the log of
every session) is in git:

    git show bcd9b6e:docs/ROADMAP.md

The one before that, `docs/ROADMAP-archive-2026-11.md` (419 items done,
with their dates), was never committed: it is on the Windows machine
only, left out through `.git/info/exclude`. Nothing here needs it.

## How to use it

- An item is `- [ ]` until it is done **and checked**: a test that runs,
  or, for what wants a desktop, the person having seen it. Then `- [x]`
  with the date and the commit: `- [x] ... (2026-12-12, a1b2c3d)`.
- An item that turns out larger is split in place. Do not tick a half.
- Something found that is not on the list goes under **Found on the
  way**, and moves into a section when it is decided.
- Every session ends with a line in the **Log**: the date, the system,
  what was done, the state the tree was left in.
- Each item says where it can be done: **L** Linux, **W** Windows,
  **M** macOS, **any** either, **person** needs you (a judgement, real
  hardware, some days of use).
- A test item that fails is not ticked: what was seen goes beside it, and
  the fault becomes an item in section 2 (or is mended at once, with a
  test that failed before it).

## Where things stand (2026-12-09)

- Version 0.7.13. Releases have installers for Windows and Linux, and
  updates on Windows; macOS is built from source.
- The window manager, the shell and the studio run on Windows, Linux and
  macOS; the lock screen and the display manager (`gevrek-dm`) on Linux.
- Since 2026-11-17 the work was done on Windows, with the Linux side
  built, linted and tested in WSL (Fedora 44). **Almost nothing of what
  was built since then has been seen on a Linux desktop**: that is
  section 1.
- The whole workspace's tests pass on Windows and in WSL, clippy says
  nothing with warnings refused on both, and the tree is as `cargo fmt`
  writes it. The macOS target was last type-checked on 2026-11-25.
- `bcd9b6e` (the panel's presses) is not pushed yet; everything before it
  is on `origin/main`.
- The check scripts that drive a real desktop (`tests/desktop`,
  `tests/nested`, `tests/vm`, `tests/wayland`) are not in this repository:
  only the crates' own tests can be run from it.

---

## 0. Working on Linux

`docs/LINUX.md` has the packages to install, how to run gevrek nested and
on the hardware, and how to log into it. What a working session needs:

**Every change**

| What | Command |
|---|---|
| Everything quick | `cargo xtask check` |
| The tests | `cargo test --workspace --exclude gevrek-win32` |
| Lints, as CI has them | `cargo clippy --workspace --all-targets --exclude gevrek-win32 -- -D warnings` |
| Formatting | `cargo fmt --all` (CI checks `cargo fmt --all --check`) |
| The Windows side, type-checked | `scripts/check-windows.sh` (once: `rustup target add x86_64-pc-windows-msvc`) |

- The model's golden files, after a change to the configuration's
  format: `GEVREK_BLESS=1 cargo test -p gevrek-model --test conformance`.
  The first run reports one failure (another test reads the files while
  they are rewritten); run it again and it passes. A new schema version
  first copies a golden file of the old version to
  `crates/model/tests/fixtures/vNN-<name>.json`.
- The studio's page pictures (`crates/studio/tests/pictures`), after a
  change to what a page shows: `GEVREK_BLESS=1 cargo test -p
  gevrek-studio --lib every_page_looks_as_its_picture`. They are compared
  on Linux only. Look at each picture that changed before it is
  committed. (On Windows this ran in WSL, where `GEVREK_BLESS` has to be
  named in `WSLENV`; on Linux it is set as it is.)
- `docs/TUTORIAL.md` is made from the lessons: `GEVREK_BLESS=1 cargo test
  -p gevrek-tutorial` writes it anew after a lesson changed.
- The engine's benches: `cargo bench -p gevrek-engine --features
  test-support`; `cargo xtask bench --keep` keeps this machine's times,
  and `cargo xtask bench` fails where a case takes a tenth longer.

- After a new dependency: `python scripts/third-party-notices.py`.
- From Windows: clippy for the whole workspace there, Linux through
  `scripts/wsl-cargo.sh` without `gevrek-win32` (`-j 3` where WSL runs out
  of memory), and `scripts/check-macos.sh`.

**Seeing a change**

- The launcher without a desktop: `cargo test -p gevrek-shell
  the_launcher_is_drawn_to_be_looked_at -- --ignored`, with the picture's
  place in `GEVREK_LOOK_OUT` and what is typed in `GEVREK_LOOK_QUERY`.
- `scripts/run-nested.sh`: the window manager, the panel, the studio and
  a terminal in one 1920x1080 window of the desktop you are on. The
  configuration is `target/nested/config.json` (the example Aurora the
  first time, kept afterwards; `--fresh` writes it anew,
  `GEVREK_CONFIG=<file>` takes another). This is the way to see most of
  section 1.
- `scripts/try-console.sh` from a text console (Ctrl+Alt+F3): the
  installed build, else `target/release`, on the real displays, beside
  the desktop you are logged into. The log is
  `~/.local/state/gevrek/console.log`. For what a nested window cannot
  show: input devices, several displays, scale, the lock, games.
- In a terminal inside gevrek: `gevrek state` (displays, workspaces,
  windows), `gevrek-studio &`, `RUST_LOG=info,...` on any program for
  its log.

**Rules kept so far**

- What works keeps working: the configuration's format, the commands,
  the protocol and what a key does stay as they are (the golden files,
  the schema's tests and `core_scenarios` hold them).
- A fault that is mended gets a test that failed before it was. Where no
  test can reach it, it is a **person** item with what to look at.
- Nothing is made faster without a number before and after.
- One thing in one commit; moving code and changing it are never the
  same commit.
- Before each commit: the tests and clippy on Linux, and
  `scripts/check-windows.sh`. The Windows side's own tests run in CI.

---

## 1. Test on Linux: built, not yet seen there

Each item says what to set, what to do and what should happen. Most can
be seen nested (`scripts/run-nested.sh`); those marked *(hardware)* want
`scripts/try-console.sh` or a login into gevrek.

### 1a. The ground, first

- [x] **L** It builds natively and every test passes, the studio's
      picture test among them (`cargo test -p gevrek-studio`). The
      pictures were drawn in WSL by the processor's Vulkan driver. If a
      page is off here, write down by how much before anything is drawn
      anew. (2026-12-10, Fedora natively: 1855 tests pass; every page
      within the picture test's 0.4 %; only the Workspaces page's picture
      drawn anew, for its new cards.)
- [x] **L** The CI's Linux job green to its end on a push (it used to
      fail at that picture test, and the nested checks were never
      reached) (2026-12-10, 6f09453).
- [ ] **person, L** The round of tests of 2026-11-17 on the desktop,
      again: nothing of it should be different.
- [ ] **person, L** The panel's clock and the lock screen's show the
      machine's own time (its zone is read by `jiff` now), and the night
      light turns at its hours.

### 1b. Workspaces, displays and the overview

- [ ] **person, L** The panel's workspace tabs; a tab renamed from the
      panel (there at once, not after a press elsewhere), twice, on each
      display. *(Two displays: hardware.)*
- [ ] **person, L** In the studio, with windows open: a workspace taken
      out, put in another order and added; a workspace of the moment
      kept. The panel follows.
- [ ] **person, L** A display plugged in and out while gevrek runs: its
      workspaces, windows and panels come back with it. *(hardware)*
- [ ] **person, L** The hot corner at the top left opens the overview
      after its moment (250 ms), and not at the start of a session.
- [ ] **person, L** The overview of the windows: smaller pictures in
      rows, each with its title; a frame around the one pointed at; the
      arrows and Tab go from picture to picture, Enter goes to one,
      Escape puts it away, a press on a picture ends it with that window
      having the keyboard.
- [ ] **person, L** A window dragged to the display beside goes there at
      the first try, to the display the pointer is on. It leaves the
      first panel's taskbar and stands on the second's as it is let go,
      tiled and floating, both ways. *(hardware)*
- [ ] **person, L** A floating window a program moves across to the
      other display stands on that display's taskbar within a second, and
      back; nothing changes panel while a workspace slides.

### 1c. Windows and layouts

- [ ] **person, L** A program on a workspace that is not shown opens a
      dialog: nothing comes up, the keyboard stays where it was, and the
      dialog is over its window when that workspace is shown.
- [ ] **person, L** On a workspace with the Floating layout a dialog
      opens over its window, and a program's first window in the middle.
- [ ] **person, L** Ten windows and more on one workspace in dwindle,
      BSP and the spiral: no tile smaller than 120 pixels; the last ones
      share the last room in rows.
- [ ] **person, L** A window on its way to another size, one whose
      program is slow to draw (a browser), and one resized with the
      pointer: the border is around the picture at every moment. A tabbed
      window that slides or grows: its strip of tabs goes with it
      (`dab7739`).
- [ ] **person, L** A workspace shown again: its windows have their
      borders as they come (`7e1cd7a`).
- [ ] **person, L** An X11 tool window with no frame that says where it
      goes is left where its program puts it (`013b953`).
- [ ] **person, L** Layout settings for every workspace
      (`desktop.layouts`, the studio's "Every workspace" and "Each
      layout"): the gaps or a layout's ratio changed there, every
      workspace follows but for what it sets itself; a workspace cycled
      through the layouts takes each one's settings; the configuration of
      before (schema 27) lays every workspace out as it did.

### 1d. Lock, login and session *(hardware)*

- [ ] **person, L** The lock screen: a second program asking for the
      lock while locked is refused; a key held as the lock comes is not
      stuck after unlocking; no window can be captured while locked.
- [ ] **person, L** A lock screen that is ended (`pkill gevrek-lock`)
      while locked comes back at the next key or button.
- [ ] **person, L** Login and logout through `gevrek-dm`: the password is
      forgotten once the session is open; a configuration is read with a
      time limit. With SELinux on, from the RPM.
- [ ] **person, L** Screen sharing of one window goes on after the window
      is given another size.
- [ ] **person, L** `gevrek stop wm` and `gevrek start wm` with the panel
      up and the studio open: both say so and go on.

### 1e. The shell and the studio

- [ ] **person, L** The shell at rest:
      `RUST_LOG=info,gevrek::frames=debug gevrek-shell` says no frame
      drawn in a half minute with nothing happening. The network is asked
      when NetworkManager says something changed (`nmcli monitor`); the
      control centre still follows the sound, the network and what plays.
- [ ] **person, L** The launcher comes up with letters first and icons
      after (icons from the shared cache).
- [ ] **person, L** Menus and hints open and look as before, one after
      another, a submenu beside its menu. A press elsewhere on the shell
      closes a menu (`5478ae3`); the control centre keeps clear of the
      panels, and its toggles can be pressed.
- [ ] **person, L** The panel is on the screen no later than before.
- [ ] **person, L** The welcome with the window manager stopped: it is
      not marked as answered, and comes again at the next start.
- [ ] **person, L** The studio opened before the window manager,
      something changed, the window manager started: the change is kept
      as a draft. A trial left to run out with the window manager stopped
      and started again meanwhile goes back.
- [ ] **person, L** A new startup program and a new scratchpad in the
      studio name kitty, not Windows Terminal.
- [ ] **person, L** The studio's Default applications: Chrome picked as
      the web browser opens links from programs (`xdg-open`, a Flatpak
      through the portal) in Chrome; the arrow beside it gives the
      system's default back.

### 1f. Panels

All of it is under `desktop.shell.panels`. The studio's Panels page sets
most of it; `gevrek panel list|add|remove|move|hide|now` the rest.

- [ ] **person, L** Several panels: a bar at the top and a rail down the
      left of one display, another panel on the second display only
      (`only_on`). Windows keep clear of all of them; a display unplugged
      and plugged in again has its panels back.
- [ ] **person, L** Words down a side (`side_text`: `rotated`, `stacked`,
      `signs`), sharp at scale 1 and 1.5
      (`desktop.platform.wayland.output_scale`).
- [ ] **person, L** The studio's Panels page: the chosen panel shown, the
      others on a press; add from a model, copy, remove. The panel's own
      menu (the other button where nothing stands) does the same.
- [ ] **person, L** `hide: always`: the panel goes a moment after the
      pointer left it, comes back at the display's edge, and clicks reach
      what is under it while it is gone. `hide: covered`: it goes when a
      window is moved onto it. `blur: true` softens what is behind.
- [ ] **person, L** The modules `load`, `media`, `custom`, `separator`;
      the month under the clock; the middle button on a window's button
      closes the window. A `custom` whose program does not exist shows
      its own words and says so in the log.
- [ ] **person, L** A hiding panel slides to its edge and back; a window
      button's hint has the window's picture, the right one where two
      windows have one title.
- [ ] **person, L** "Move what stands on it" in the panel's own menu: a
      module moved within its side, to another side and to an empty one;
      nothing else is pressed meanwhile; the same line ends it; kept in
      the configuration.
- [ ] **person, L** Each of the panel's menus (layouts, notices, the
      devices to play on, a button's windows, what can be done with one,
      the month, the panel's own) opens and does what it did.
- [ ] **person, L** Pinned programs (`pins`, `panel/pins.json` in the
      state folder), stage by stage:
      1. a program pinned from its window's menu and by `gevrek pins add
         <app>`, started from its pin, its windows under the pin; pins
         dragged among each other; `running: mixed` and `hidden`; a
         Flatpak found under its pin;
      2. a pin carried among the others and off the panel (unpinned, in a
         puff); a window's button put among the pins; a file, a folder
         and a browser's address dropped from another program; `gevrek
         pins lock`; `animations.reduce_motion`;
      3. `task_press`: `list`, `pictures`, `cycle`, `minimize`; the wheel
         through a program's windows; a key bound to
         `{"command": "pins", "action": {"kind": "activate", "index": 1}}`
         with the numbers shown while its modifiers are held; the
         keyboard mode (`gevrek pins keys`) given and given back; a
         program shown starting until its window comes;
      4. dots, the pill of the window in use; a download's progress in
         Firefox and a chat's count (`com.canonical.Unity.LauncherEntry`);
         a refused focus request and an X11 urgency hint make a button
         bounce, then glow; a video muted from its button; a desktop
         entry's actions and recent files in the button's menu;
      5. two displays with lists of their own (`pins_per_display`), a dock
         with `magnify`, the studio's card "Pinned programs", Orca reading
         the taskbar.

### 1g. The panel's looks (section 2f of the old roadmap)

Built on Windows from 2026-12-09, each in one commit, tested headless,
never seen on any desktop. A panel to see most of them at once, in
`desktop.shell.panels` (with `desktop.shell.screen_corners: 12` beside
it):

```json
{
  "id": "looks", "edge": "top", "style": "islands", "margin": 8,
  "corners": [16, 16, 4, 4], "shadow": true, "outline": 1,
  "capsule": { "fill": "raised", "padding": 8, "inset": 4 },
  "workspaces": { "style": "pills", "hide_empty": false },
  "groups": [{ "modules": ["clock", "battery", "network"], "fold": true }],
  "looks": {
    "clock": { "size": 130, "colour": [240, 200, 120] },
    "layout": { "peek": true,
                "presses": { "middle": { "run": { "command": "exec", "program": "foot" } } } },
    "sound": { "no_capsule": true }
  },
  "presses": { "wheel_down": "nothing" },
  "left": ["workspaces", "layout"], "centre": ["clock", "battery", "network"],
  "right": ["sound", "tray", "control_centre"]
}
```

- [ ] **person, L** The theme for other programs (`b6a44b1`):
      `desktop.appearance.theme` with `palette: "wallpaper"` (and each
      `scheme`: `tonal_spot`, `vibrant`, `expressive`, `neutral`,
      `fidelity`, `monochrome`) and `apply_to: ["gtk", "qt", "kitty",
      "foot", "alacritty", "wezterm"]`. Each program seen taking the
      colours (GTK 3 and 4, KDE and qt5ct/qt6ct, the terminals; kitty at
      once, the others when started), `light: true` giving them the light
      version, a template of one's own (`templates/<name>.json` beside the
      configuration), and all of it taken back when a program is no longer
      named. A change of wallpaper seen in a terminal. The studio's theme
      card shows how each one went.
- [ ] **person, L** Shadow and outline (`b6a44b1`):
      `desktop.shell.shadow` (`direction`, `size`, `strength`) cast by a
      panel with `shadow: true`, over a maximized window, a press in the
      shadow reaching the window; a top, a bottom and a side panel;
      islands with `outline`; a panel that hides.
- [ ] **person, L** Corners (`d1f9cef`): `corners` (top left, top right,
      bottom right, bottom left), islands too, the blur behind following
      the roundest; `flare` on a panel with `margin: 0`: it curves into the
      windows at both ends, and a narrower one into the display beside it.
- [ ] **person, L** The display's own corners (`f0939d1`,
      `desktop.shell.screen_corners`): black outside the curve at each
      display's four corners, over a panel and over a full-screen window;
      the pointer goes through them; no room taken from the panels.
- [ ] **person, L** Pills behind modules (`0027ca6`, `capsule`): each
      `fill`, a `colour` of its own, `opacity`, `outline`, `radius`; no
      pill for a module that shows nothing; a panel with `fit: content` as
      wide as its pills.
- [ ] **person, L** A module's own look (`4fcc25c`, `looks`): `size`,
      `colour`, `icon_colour`, `passive` (a press does nothing), its own
      `capsule` or `no_capsule`.
- [ ] **person, L** The workspaces module's styles (`f9f3758`,
      `workspaces.style`): `tabs`, `pills` (a pill sliding as the shown
      workspace changes), `minimal`, `focus` (the program with the
      keyboard in the shown one's pill); the colours for shown, with
      windows, empty and asking for attention; `hide_empty`,
      `label_length`, `separator`.
- [ ] **person, L** Folds and peek (`fcd75c4`): a group with `fold: true`
      (`folds` until schema 30) opens under the pointer and closes after; a
      `peek` module shows its sign alone, its words sliding out under the
      pointer; a panel with `fit: content` grows with them.
- [ ] **person, L** The privacy mark (`desktop.shell.privacy`): on
      every panel while a program records from the microphone (not one
      that only listens to what plays), holds a camera open, or (Windows)
      takes pictures of the screen without its border, and while gevrek
      shares the screen (where the separate "sharing" mark was); a sign
      each in its colour, gone when nothing is in use. Its hint names the
      programs; a press lists them, mutes the microphone and lets it be
      heard again, and ends gevrek's sharing. On Windows it comes within a
      moment of a program starting to record (the system's records are
      watched); on Linux within three seconds. `enabled: false` brings the
      sharing mark back.
- [ ] **person, L** Groups on one pill, and presses through: the modules
      of a `groups` entry on one pill where the first of them stands (the
      panel's pill, or the group's own `capsule`), folding inside it with
      `fold`; made by putting one module down on the middle of another,
      on the panel while its modules are placed and in the studio's rows
      (the target fills; the studio numbers the group's pieces), and left
      by dragging one elsewhere. `presses_through: true` on a panel drawn
      as one strip: a press between its modules reaches the desktop, or the
      window under a floating panel; the modules still take theirs.
- [ ] **person, L** Smaller looks (`933acaf`): `animations.speed` (25 to
      400) makes the window manager's, the lock's and the shell's motion
      slower or faster, panels sliding and folding too, and reduce-motion
      still wins; `desktop.shell.icon_tint` (`enabled`, `colour`,
      `taskbar`, `tray`, `launcher`); a panel over a full-screen window
      while one of its menus or the control centre is open, back under it
      after; `gevrek panel now hide|show|toggle|keep-room|free-room|
      toggle-room [id]`, undone by the next reload.
- [ ] **person, L** Presses (`bcd9b6e`): a module's `presses` (`left`,
      `middle`, `right`, `wheel_up`, `wheel_down`; `"nothing"` or
      `{"run": <command>}`) do what they say instead of what the module
      does; on the panel itself, where nothing stands, they replace its
      menu and the wheel's going through the workspaces; off while the
      modules are being placed.
- [ ] **person, L** Copies of a module: `clock#2` with its own
      `copies.clock#2.clock_format` beside the clock, and `custom#mail`
      with a program of its own, each asked on its own; a look
      (`looks.clock#2`) for the copy only. In the studio, "Clock 2" under
      "Not on it" once a clock stands on the panel.

### 1h. The tutorial

- [ ] **person, L** The tour from the welcome to its last step: the lesson
      on workspaces goes to the tutorial's own second workspace; "make this
      window wider" works in Dwindle; "let this window float" is seen done.
- [ ] **person, L** The chapters (`gevrek tutorial` offers them after the
      tour): each step can be done as the card says, and what the card says
      is so. With one display, the lesson on displays is only shown, and
      says why.
- [ ] **person, L** A shell started after an update that brought lessons
      shows the message once, and it reads well.

### 1i. Real hardware *(hardware)*

- [ ] **person, L** gevrek on physical hardware from a text console. So
      far it ran nested and in a virtual machine only.
- [ ] **person, L** Games: Steam, a native game, a Proton game, a game in
      gamescope; what was tried written into `docs/GAMES.md`.
- [ ] **person, L** NVIDIA's own driver: a full-screen program's buffer
      handed straight to the display.
- [ ] **person, L** Fingers on a real touchpad: the studio's gestures page
      and three-finger swipes on the desktop.
- [ ] **person, L** A high-density display, and a scale set per output
      (`output_scales`).

---

## 2. Build next

In this order. Each is built with its tests, checked as section 0 says,
and becomes a test item in section 1 until it is seen.

### 2a. The panel ideas left (from Noctalia)

- [x] **any** Copies of a module with settings of their own (two clocks,
      each with its format; two `custom`s): a module named with a suffix
      (`clock#2`) whose `looks` and settings are its own (2026-12-10;
      seeing it is in 1f).
- [x] **any** Several modules in one pill: a group named in the panel
      whose modules share one capsule (`groups` of a panel; `capsule`).
- [x] **any** Rules for notifications by program: popup or not, kept in
      the history or not, a sound, through Do Not Disturb or not
      *(2027-01-01: `desktop.shell.notifications.rules`)*. (gevrek counts
      none as unread, so one that is taken back has nothing to change.)
- [x] **any** Smart hiding for panels and docks: in sight on an empty
      workspace, out of sight once it has windows *(2027-01-01:
      `hide: occupied`)*.
- [x] **L** A privacy module (`desktop.shell.privacy`, on Windows too): the microphone, the camera and the screen
      shared, and by which program (PipeWire's nodes and the portal's
      sessions on Linux; the Windows half after).
- [x] **any** A module's own font file, and with it its weight (its own
      font family put into each surface's fonts) *(2027-01-01: `font` takes
      `Inter SemiBold` or a file's path)*.

### 2b. For the window manager (from Noctalia)

- [x] **any** Why a window is not shown directly (a rule, a workspace, a
      scratchpad), asked from the command line *(2027-01-01: `gevrek
      why`)*.
- [x] **any** Rules for the window shared, and a window kept out of
      pictures of the screen *(2027-01-01: `IsShared`, `HideFromCapture`;
      on Linux, where gevrek draws the pictures)*.
- [x] **L** What a screen share shows, changed while it runs *(2027-01-01:
      `share_other`; tried with a real PipeWire stream, but not in the
      card's buffers)*.
- [x] **L** Virtual displays (for sharing one, or a headless session)
      *(2027-01-01: `gevrek virtual-display`; tried in a session in memory)*.
- [ ] **person** A virtual display beside real ones, on the graphics card:
      that one is shared, and the real ones run as before.
- [x] **any** Hidden tabs kept at full size *(they were: held by a test
      since 2027-01-01)*.
- [x] **any** A one-off "tile these now" *(2027-01-01: `gevrek
      tile-once`)*.
- [x] **any** Settings changed while running kept in memory only, until
      saved *(2027-01-01: `gevrek set`, `gevrek unsaved`)*.
- [x] **any** A configuration's fault shown on the screen while the last
      good one holds *(2027-01-01: the notice `configuration-fault`)*.
- [x] **L** Sandboxed programs kept from what they need not have
      *(2027-01-01: `sandbox.rs`, `trusted_sandboxes`)*.
- [ ] **person** The same with a real Flatpak: it opens, and the log says
      whose sandbox it is.

### 2c. Smaller things (from Noctalia)

- [x] **L** The login screen given the person's look *(2027-01-01:
      `login_look.rs`, `remember.rs`; seen without `gevrek-dm`, in a
      session without a display)*.
- [ ] **person** A real login after one: theme, pointer, scale and places of
      the displays as on the desktop, and a display that is off there is on.
- [ ] **person** The launcher, seen on a desktop (built 2026-12-30, held by
      tests): ranked by use and by what was chosen for the same letters, a
      calculator with units and times, `/` for what can be typed, links and
      a web search, short names, a dot under what is open.
- [x] **any** The launcher: a picker for scripts (`run`).
- [ ] **person** The launcher's tools (`crates/launch`, built 2027-01-01,
      held by tests), seen on a desktop: above all what tests do not
      reach, pasting with Ctrl+Enter, `ssh` in a terminal, sleep and the
      like, keeping awake.
- [x] **any** More of what Switchblade's launcher does: snippets that put
      themselves in while one types, pictures among what was copied, reading
      text and codes off the screen, a colour picker, GIFs, a calculator's
      past over a restart, menu items and tabs (Windows), previews beside the
      list, keys for single lines, extensions, `gevrek ask`, `gevrek mcp` and
      `gevrek://`.
- [ ] **person** The same, seen on a desktop: what tests do not reach is a
      snippet put into another program, a picture put back on the clipboard,
      choosing a part of the screen and a colour, changing the sound's
      device, a browser's tabs, a program taken off or started again, two
      taps of a key and Caps Lock as four keys, confetti, `gevrek links on`.
- What is left of it has a section of its own, 2g.
- [x] **any** The clipboard's history kept encrypted (Windows; elsewhere in
      files only the person can read).
- [x] **any** A surface waits a moment for its icons before it is shown
      *(2027-01-01: `patience.rs`, 60 ms at the most)*.
- [x] **any** The first state read is no change *(2027-01-01: the volume on
      Windows, beacon's programs that waited already; the rest was so)*.
- [x] **any** A page saying what gevrek is not *(2027-01-01:
      `WHAT_IT_IS_NOT.md`)*.

### 2d. The tutorial

- [x] **L** The ring around what a step is about, on Linux: a compositor
      places a shell's surface itself, so four thin surfaces cannot be put
      at a rectangle. Either one surface over the display with a
      see-through ground, or the compositor draws the ring when asked.
- [x] **any** A ring around the shell's own surfaces (the launcher, the
      control centre): the shell knows where it put them.
- [x] **any** The welcome folds into the coach's card instead of closing.
- [x] **any** Scratchpads: the lesson does something (a scratchpad of the
      tutorial's own, called and put away by its key); it is only read now.
- [x] **any** Key bindings, window rules and the look: the lesson's steps
      are only read; the studio's own marks are not there.
- [x] **any** A chapter taken by its name (`gevrek tutorial <lesson>`, a
      list in the studio).
- [x] **any** The person's own keys on one page, made from their
      configuration: at the tour's end and from the studio.
- [x] **any** "How do I": after a `?` the launcher finds lessons and keys
      by what they do.
- [ ] **person** The same tour played on a real desktop by the check scripts,
      once they are back (section 5): it is the person who has them.

### 2e. Faults and speed, left from the pass before 0.7.0

Linux's first:

- [x] **L** The `unsafe` of Linux read through as Windows' was (the
      compositor, the session, the lock), a line beside each block, and
      the lint that refuses a block without one switched on for Linux.
      (The lint is on for the whole workspace, in one place, macOS too.
      Two things were found: a layout of a made-up keyboard was mapped, and
      `initgroups` was called between fork and exec.)
- [x] **L** Nothing left behind over time in the compositor without a
      display: clients that come and go by the thousand, surfaces and
      buffers counted before and after.
      (`tests/nothing_left.rs` counts all memory and files; X11's
      windows are not in it.)
- [x] **L** The compositor draws what changed and no more, each display by
      itself; what a frame is made of is kept from the frame before where
      it is the same.
      (A commit asks for a frame where its window is seen alone. Putting
      the list of a frame together is 24 µs for 20 windows: not kept. Not
      yet seen on two real displays.)
- [x] **L** The session's worker, the last thing read from outside that
      was not spoilt in a test.

Either system:

- [x] **any** The numbers of a still gevrek written into the log on the
      person's machine: processor and memory of the window manager and the
      shell over five minutes, the time from start to the first layout,
      the size of the programs. *(Done 2027-01-01: `gevrek_logging::
      numbers`. Before this, in 7.7 hours on the person's machine, the
      shell took 191 s of the processor and the window manager 163 s.)*
- [x] **any** A still desktop does nothing: every timer that fires by
      itself is named and stays only where nothing else can wake what it
      wakes. *(Done 2027-01-01. On Linux a still session made 123 passes a
      second with a turning border, and now one for each step of it, 15;
      without one, one a second. The server slept five times a second to
      see whether it was to end: told now. The shell asked Windows for its
      22 sound devices every second and a half, to know what plays: only
      for what plays, and only while a taskbar shows it. What stays looks
      for what nobody tells of, and says so where it is: `State::
      host_rests`, `wait.rs`, the input hooks' watch, the headless
      session's own beat, and two wakes a second of a library's (the
      `blocking` crate's, under the message bus).)*
- [x] **any** The state put together only when something changed, and
      only what is asked for; told once a pass, not once an event. *(Done
      2027-01-01: one rule for every system, `Published::
      publish_when_due`; Linux put it together four times a second,
      macOS once.)*
- [x] **any** The shell reads the system as often as it can change and no
      oftener, and not for a module that is not shown. *(Done 2027-01-01:
      the sounds, above; the panel's helper thread and the automation
      graph's rest until something comes in, where they looked four times
      a second.)*
- [x] **any** The studio does not lay out a page that did not change; the
      schema and the form's lists are made once. *(Done 2027-01-01. A page
      takes 0.1 to 1.4 ms, the raw text of a whole configuration 6
      (`what_a_page_costs`), and is drawn when something happens; the page
      of animations drew itself with every picture of the display, and
      rests now while its samples do.)*
- [x] **any** From start to the first layout, and a reload: what is read
      or made twice is read or made once. *(Measured 2027-01-01, and left:
      a configuration of 120 KB is read and brought up to date in 1.4 ms,
      checked in 0.25. It is read two or three times at a start; how long
      the first layout took is in the log.)*
- [x] **any** The 71 places that sleep: each waits for what it waits for
      (an event, an answer, a time limit), or says why it cannot. *(Done
      2027-01-01: 110 by then, most of them a pause that is meant. Those
      that could be told are told; 30 say now why they look.)*
- [x] **any** An index (`list[i]`) and a poisoned lock on the paths that
      run while the desktop does, gone through as `unwrap` was. *(Done
      2027-01-01: no lock is unwrapped; of some 1200 indexes one could fall
      over, Tab on two machines' names that begin alike up to half a
      letter. What is typed in the launcher and read from other programs'
      files is now held against nonsense by a test.)*
- [x] **any** The large files have their behaviour held by tests, then are
      split, each part moved as it is with its tests, nothing changed in
      the same commit (`window_manager.rs`, `settings.rs`, the Linux
      shell's `main.rs`, `server/src/lib.rs`, `panel.rs`).
      *(Done on 2027-01-01: each is a folder of its name now, by subject.
      Compared line by line with what was there, and the same tests pass:
      2454 on Windows, 2053 on Linux.)*
- [x] **any** One way to do a thing where there are two (listed here as
      they are found). *(Found by looking for functions with the same body,
      2027-01-01, and made one: the tabs of a stackbar, a window's class,
      gevrek's own classes, `%41` in an address, the two settings of
      Windows' look, the graphics device made ahead, the appearance put on
      every window, what the tutorial asks for, a program's file name, a
      pin's kind.)*
- [x] **any** The log read through at each level: a fault says what was
      being done and to which window; nothing is said a hundred times a
      second (the server's line for every state request is one). *(Done
      2027-01-01, from a day's log on Windows and a session's on Linux. The
      warning that the hooks were gone came 45 times for nothing: the empty
      input a program sends before it takes the foreground was most likely
      taken for a person's; it asks for more now. To be seen: that it stays
      away.)*
- [x] **any** Only if a number says so: a rule match that does not regard
      case lowers both texts first; the state made into JSON at the asking
      end; a reload's plan; checking a configuration.
      *(Measured on 2027-01-01 (`cargo bench`), and no number says so: 20
      rules against 50 windows 8 µs (the texts are compared where they
      stand since 2e's earlier pass); the state into JSON 0.2 ms; a
      reload's plan 0.8 ms and a configuration checked 0.2 ms, both only
      when a configuration is given.)*

### 2f. Status, the Space layout and terminals (with beacon)

Decided on 2027-01-01, after a look through ratspace. gevrek keeps no
terminal of its own: beacon owns the shells, their sessions and what is
in them, gevrek the windows and what wants the person. gevrek talks to
beacon through `beacon ctl` and its JSON only, never its inner protocol,
so each works without the other. Beacon's half is in beacon's own
`ROADMAP.md`, under the same phases. Sizes: S, M, L.

**Phase 1: what runs, and what needs you**

- [x] **any** (M) 1.4 Program status: `gevrek status working "Compiling"
      --progress 37`, for any terminal or script; states working,
      waiting, done and error. Told with its window (`--window` where
      several windows are of one process, as Windows Terminal's are),
      and gone with it. *(Built 2027-01-01; a waiting one has its window
      ask for attention, which the panel shows already. Seen to work on
      Linux, without a display; left: on Windows. A beacon shell kept by
      its daemon has no window above it: beacon is asked for it.)*
- [x] **any** (S-M) 1.5 A panel module with what runs and what waits,
      from `gevrek status` and from beacon (`beacon ctl watch`). *(Built
      2027-01-01: `programs`. Seen to work on Linux, without a display;
      left: on Windows, and with beacon 1.0.9's own windows.)*
- [x] **any** (S) 1.6 A command and a key that go to what needs the
      person (a window that asks for attention, a status or a beacon pane
      that waits), and back to where they were. *(Built 2027-01-01: the
      shell's `next_waiting`, Super+Shift+N in new configurations. Seen to
      work on Linux, without a display; left: on Windows.)*
- [x] **any** (S-M) 1.7 `gevrek confirm "Deploy?" && deploy.sh`: a question
      answered on a card, its answer the exit code. The question goes
      when the program that asked does. *(Built 2027-01-01. The card takes
      no key; `next_waiting` opens the question in a box that does. Seen to
      work on Linux, without a display; left: on Windows.)*
- [x] **any** (S) 1.8 Beacon's sessions in the launcher: open, go to,
      make one. *(Built 2027-01-01: the tool `beacon`. Seen to work on
      Linux, without a display and with a stand-in for beacon; left: with
      beacon's own windows, on Windows and on Linux.)*

- [ ] **person, W** 1.4 to 1.8 seen on a running Windows desktop, with
      beacon's own windows, and a question of `gevrek confirm` answered by
      the mouse and, after Super+Shift+N, by the keyboard.

**Phase 2: small ones, in any order**

- [x] **any** (S) 2.1 Live custom modules: a program that keeps running
      and writes a line for each change, with colour and presses, beside
      the one that is run again and again. *(Built 2027-01-01: `live` of
      the module `custom`. Left: seen on a running desktop.)*
- [x] **any** (S) 2.2 An emoji and symbol picker. *(The launcher's `emoji`,
      2c.)*
- [x] **any** (S) 2.3 Beacon among the programs that follow the theme's
      colours. *(Built 2027-01-01: `beacon` in the theme's `apply_to`, with
      beacon 1.0.10, which reads a `theme.toml` beside its settings. Left:
      seen on a running desktop.)*

- [ ] **person** 2.1 and 2.3 seen on a running desktop.

**Phase 3: the Space layout**

A workspace whose windows stand on a canvas larger than the display, with
one camera on one display. Windows are real at full size; zoomed out they
are live pictures, as in the overview.

- [x] **W** (S) 3.1 Tried first, in a program of its own: are the live
      pictures of windows off the screen kept up to date, and does moving
      many windows at once stay smooth? 3.2 to 3.4 on Windows follow from
      the answer. *(2027-01-01, `cargo run -p gevrek-win32 --example
      space_trial`: yes to both, so:*
      - *Zoomed out, a window is not hidden (`SW_HIDE` stops its picture) but
        let through wholly (layered, alpha 0), wherever it stands. At full
        size those out of view are hidden, as the scrolling layout does.*
      - *While the camera moves, pictures move and not the windows: 24 of
        them in 0.6 ms of a frame, and no program is waited for. The windows
        are put in place once, when it rests.*
      - *The canvas is gevrek's own, in its own numbers: Windows puts no
        window further than 32767 from the origin.*
      - *Not tried: whether browsers go on drawing out of sight; they
        decide that themselves.)*
- [x] **any** (L) 3.2 The layout: canvas, camera, placing, focus by
      direction, positions kept. *(2027-01-01, `LayoutType::Space`,
      `layout-set space`; `layouts/space.rs` and `Workspace::lay_on_canvas`:*
      - *A window that opens gets the nearest free room beside the one with
        the keyboard; no other moves. Chosen for windows already laid out,
        they stay where they are.*
      - *Places are kept by window: minimised, floating, under another
        layout, and over a restart of gevrek while the windows stay open.*
      - *Dragging, resizing, `MoveActive` and the keys that swap change
        places on the canvas; the view follows the keyboard.*
      - *On Windows a window partly out of view is hidden unless
        `cut_columns_at_displays` is on, as on the strip.*
      - *Seen on a headless Linux desktop with real windows (12 checks);
        not yet on a running Windows desktop.)*
- [x] **any** (M) 3.3 Super+O zooms out to where the windows really are.
      *(2027-01-01, `Workspace::zoomed_out` and `layouts/space.rs`:*
      - *Every window of the canvas is seen at once, all smaller by one
        measure, those out of view included; floating ones lie over the
        part that was in view.*
      - *A window that is chosen has the view go to it, and the pictures
        land where the windows will be. Left without a choice, everything
        is as it was.*
      - *On Windows a window out of view is shown, see-through, for as long
        as it has a picture, and hidden again after.*
      - *Seen on a headless Linux desktop with real windows; on Windows
        with windows of the tests' own, not yet on a running desktop.)*
- [x] **any** (M-L) 3.4 Dragging, panning and zooming while zoomed out.
      *(2027-01-01, `far_view.rs` in the engine, the same on every desktop;
      the desktops only show its pictures and tell it of the mouse:*
      - *A picture dragged takes its window along; the ground dragged moves
        the whole; the wheel and `=`, `-`, `0` go nearer, further and back
        to all of it; near enough is full size, with the keyboard on the
        window under the pointer.*
      - *No window is moved meanwhile: the canvas is told when the overview
        is over (on Linux when the button comes up).*
      - *On Windows a picture is cut off at its display's edge, so that the
        canvas is not seen on the display beside.*
      - *Found on the way: with `focus_follows_mouse` on Linux the pointer
        ended an overview by going over a picture.*
      - *Held by tests on Windows and Linux; not yet seen on a running
        Windows desktop, nor with a touchpad.)*
- [x] **any** (M) 3.5 Snapping, tidying up, a small map.
      *(2027-01-01:*
      - *Edges let go of near to another's meet them, at full size and from
        far away (`desktop.layouts.space.snap`; `space::caught`). Not for a
        window moved by a key: a small step would be taken back.*
      - *`gevrek tidy-space`, and `T` from far away: even rows, none on
        another; what is tidy stays (`space::tidied`).*
      - *The panel's module `map`; the state tells of the canvas (`canvas`).*
      - *Seen on a headless Linux desktop with real windows; not yet on a
        running Windows desktop.)*
- [x] **any** (M) 3.6 What using it showed. *(2027-01-01:*
      - *A map of the space in a corner of its display, while something is
        out of view (`desktop.shell.space_map`, `minimap.rs`); the event
        `layout.canvas_changed` tells when the canvas is seen otherwise.*
      - *A window that floats is dragged from far away.*
      - *On Windows what is around a window that is cut at its display's
        edge (border, glow, tint, tabs) is cut with it, and the window is
        whole in the overview.)*
- [x] **W** (M) 3.7 A space that stays far away
      (`desktop.layouts.space.stays_far`, off by itself). *(2027-01-01,
      `executor/far.rs`: held by tests of the engine and of windows of the
      tests' own. One display at a time. Linux and macOS have it not yet.)*
- [ ] **person** 3.7 on a running Windows desktop: going near and far again,
      another workspace and back, work on the display beside meanwhile, and
      what the live pictures cost over a day.
- [ ] **person** 3.6 on a running Windows desktop: the map, a border at the
      edge between two displays, a cut window in Super+O.

**Phase 4: nothing is lost**

- [x] **any** (L) 4.4 Saved workflows: programs, folders, layout, beacon
      sessions and places on a canvas, opened again under a name. After
      3.2 and beacon's 4.1. *(2027-01-01: `gevrek workflow`, and
      `workflow` in the launcher; windows that were tabs of one group are
      that again. Left: seen on a running Windows desktop.)*

**Phase 5: automation and remote**

- [x] **any** (M-L) 5.1 More triggers for automations: a file changed, a
      command finished, the battery, a notification, a session waiting.
      *(2027-01-01: five nodes of the graph. On Windows only gevrek's own
      notifications: others are told to packaged programs alone.)*
- [x] **any** (M each) 5.2 Remote windows: files carried, notifications,
      the delay shown, a pairing code. *(2027-01-01. Left: seen between two
      machines; files dropped on a window on Wayland, which its library
      does not tell of.)*
- [x] **any** (L) 5.4 One beacon pane in a window of its own, tiled by
      gevrek (with beacon). *(2027-01-01: `beacon --pane`, beacon's own
      command for it, and the launcher's `beacon`. A workflow opens such a
      window again without bars.)*
- [x] **any** (M-L) 5.5 Dictation. *(2027-01-01: the action `dictate`, with
      whisper.cpp or another program of the person's own; with `live` what
      is heard is shown while one speaks. Left: seen with a real
      microphone.)*

### 2g. The launcher: what is left after Switchblade's

Written down on 2027-01-01, when the launcher's tools (2c) were merged.
"Switchblade's" paths are in its own source. What only macOS lacks is in
section 4. Nothing of it stands before 2f's phase 1; the faults come first,
the small ones go beside 2f's phase 2, the large ones wait for a decision or
for a pass of their own. Sizes as in 2f.

**Faults**

- [x] **any** (S) G1 A tool that has an answer is not followed by files that
      match loosely: `gevrek ask "72 f to c"` printed the degrees and then
      files with those letters somewhere in their names. *(2027-01-01: with
      an answer, every word has to begin a word of the file's name.)*
- [x] **W** (S-M) G2 Snippets are not put in where a password is typed: such
      a field is not told apart from others (`crates/system/src/typing.rs`).
      *(Built 2027-01-01. Left: seen in a browser, and in a program that
      draws its fields itself.)*
- [x] **W** (M) G3 `menu` finds what is in a menu a program draws itself
      *(2027-01-01)*: its title is chosen, the menu is opened, read and
      closed, and its items are listed (`crates/system/src/controls.rs`).

**Small, in any order**

- [x] **any** (S) G4 A half goes on across the displays when asked for
      again, where `half_again` says so *(2027-01-01)*; else it goes through
      a half, two thirds and a third.
- [x] **any** (S) G5 Hiding a program's windows, and showing them again:
      `hide` and `show` *(2027-01-01)*.
- [x] **W** (S) G6 Caps Lock as four keys: another key instead of it,
      without Shift, and what a tap alone does. *(Built 2027-01-01:
      `hyper_key`, `hyper_shift`, `hyper_alone`. Left: pressed by hand.)*
- [x] **any** (M) G7 `shots` finds a picture of the screen by the words in
      it, not only by its file's name *(2027-01-01: `shots.rs`)*.
- [x] **any** (S-M) G8 GIFs move in the list; GIPHY as a second source.
      *(Built 2027-01-01. Left: asked with a real key of each.)*
- [x] **any** (M) G9 Files dragged out of the launcher. *(Built 2027-01-01,
      tried on Linux. Left: by hand on Windows.)*
- [x] **any** (S-M) G10 `.rayconfig` files read by the import *(2027-01-01:
      the snippets and the quicklinks, `rayconfig.rs`. Not what was copied
      in Raycast: passwords are among it, and gevrek keeps on the disk only
      what one tells it to)*.
- [x] **any** (S-M) G11 Emoji put together: up to six in a row kept under a
      name, found as any emoji is and copied whole. Switchblade's:
      `src/emoji/emoji_combos.blood`. *(2027-01-01: `combos.rs`.)*
- [x] **any** (S) G12 A page with what is new *(2027-01-01: written in
      `CHANGELOG.md`, shown by the studio and by `news` in the launcher)*.
- [x] **any** (S) G13 A page on keeping the settings the same on several
      machines: which files may go into a repository, which hold something
      private and which never leave the machine. Switchblade syncs nothing
      itself either, it has such a page. *(2027-01-01: `SYNC.md`.)*

- [ ] **person** G2 seen in a browser and in a program that draws its fields
      itself; G6 pressed by hand; G8 asked with a real key of each; G9 by
      hand on Windows.

**What works on Windows and not on Linux**

- [x] **L** (M) G14 Menu items and tabs (`accessible.rs`)
      *(2027-01-01)*. GTK 4 does not say what is in a closed menu.
- [x] **L** (M) G15 Snippets while one types, and a modifier pressed twice
      *(2027-01-01)*: the compositor hears them (`typed.rs`) and tells no
      program what is typed. Texts are typed without `wtype` now. Four keys on
      Caps Lock are there by `caps:hyper`.
- [x] **L** (S-M) G16 Formatted text put back on the clipboard, and
      `copies_not_from` *(2027-01-01)*.
- [x] **L** (M) G17 `uninstall`, and "Open with…" *(2027-01-01)*.
- [x] **L** (S) G18 Newer emoji drawn, in their colours, from the system's
      font; the same on macOS and Windows *(2027-01-01)*.

**Large**

- [x] **any** (M) G19 Cards under the empty field *(2027-01-01)*: what is
      next, a timer, what plays, and where they are asked for the weather,
      shares' prices and the text copied last
      (`desktop.shell.launcher.cards`; `Tools::cards`).
- [x] **any** (L) G20 The camera in the launcher *(2027-01-01)*: `camera`
      shows a live picture, mirrored, keeps a photo and reads QR codes held
      up to it, on Windows and Linux (`crates/system/src/camera.rs`).
- [ ] **person, W** G20 seen with a real camera: `cargo test -p gevrek-system
      --lib a_real_camera -- --ignored --nocapture`, then `camera ` in the
      launcher.
- [ ] **M** G20 on macOS, through AVFoundation, once a Mac is there to try
      it on. Until then `camera` opens Photo Booth.
- [x] **person** G21 Plugins in WebAssembly, decided *(2027-01-01)*: yes, of
      a kind of gevrek's own (Switchblade's do not run). Agreed to at the
      install, one may reach storage of its own, the machines it names, the
      clipboard, and windows with their commands.
- [x] **any** (L) G22 Plugins *(2027-01-01)*: `crates/launch/src/plugins.rs`
      on `wasmi`, with limits on memory and work, secrets and storage, lines
      in the list and cards; `gevrek ext install`, `list`, `remove` and
      `secret`. What is written for it is in `docs/PLUGINS.md`, an example in
      `docs/extension`.
- [ ] **person** G22 tried in the launcher itself: build and install the
      example (`docs/PLUGINS.md`), then `tally coffee`, Enter, and the card
      once the launcher's `cards` have `"extensions"`.

---

## 3. Waiting for Windows

What only the Windows machine can show. Nothing here blocks the Linux
work.

- [ ] **person, W** A new window comes in without flicker (Obsidian, a
      browser) with the Scale and the Slide entrance.
- [ ] **person, W** On its way to another size, a window's border and
      strip of tabs go around where the window is (`cdbc395`).
- [ ] **person, W** Maximizing is gevrek's own: a double press on a title
      bar, its box and a drag to the top edge fill the room beside the
      panel, and the same undoes it; Super+M; a maximized window dragged
      with the Windows key. Full screen (Super+Shift+F) over the panel
      while it has the keyboard, under it with another window in front.
- [ ] **person, W** The control centre and the notification centre stay
      open with a TeamViewer session in front, and go on a press
      elsewhere.
- [ ] **person, W** The helper for elevated windows: found, bindings
      reach it, it comes back after it was ended, `gevrek elevated
      install` registers its task; the launcher starts a program elevated;
      an elevated window is tiled, moved and closed as the others.
- [ ] **person, W** After a fault in a pass (`GEVREK_INJECT_FAULT=panic`)
      a dimmed, cut, full-screen or title-less window is as before; a
      window opened while paused is seen; a black border is black; full
      screen made by gevrek is undone by `gevrek stop`.
- [ ] **person, W** The keys and the mouse answer as before with the input
      hooks renewed every half minute; borders, strips and tints come and
      go as before.
- [ ] **person, W** Borders around nothing, and a window dragged to the
      other display: gone for a day of use.
- [ ] **person, W** A still desktop wakes less:
      `RUST_LOG=info,gevrek::passes=debug` left alone says a few passes a
      second; a menu in a program with many windows does not stutter; a
      change of workspace with elevated windows; borders through a change
      of workspace; the time of a pass over a while of ordinary use,
      written into the log.
- [ ] **person, W** Scale: the panel at 100, 125 and 150 % and through a
      change of scale; a layout's gaps and borders the same; the studio's
      scale toggles set the display's scale and give the old one back.
- [ ] **person, W** The overview with many windows on both displays; the
      hot corner with the panel at the top left; the two settings of the
      workspace slide and what they cost the graphics card.
- [ ] **person, W** The setup program with the helper's checkbox, an
      update over it, the uninstall.
- [ ] **person, W** The tidying after a gevrek that stopped in the middle
      of a lesson: practice windows gone, the workspace closed, the one of
      before shown.
- [ ] **person, W** All of section 1f and 1g on Windows too (packaged
      programs such as Windows Terminal under their pins, Narrator on the
      taskbar, `windows` and `windows-terminal` in the theme's `apply_to`).
- [ ] **person, W** The studio's Default applications: the kinds and their
      programs are listed; Change… on `.txt` opens Windows' chooser (a
      file name that does not exist is enough for it), on the web browser
      the Settings' default apps; Read again shows the new choice.
- [ ] **person, W** The person's own configuration tidied in the studio
      (`Saturn`, `Gevrek`, `Web` are names with `1`, `Gevrek2`, `4` as
      titles on one display; `Gitem-2` and `gitem` are strays).

## 4. macOS

- [x] **M** Type-checked again (`scripts/check-macos.sh`), here and in
      the CI's macOS job (2026-12-10, 6f09453).
- [x] **any** The `unsafe` of macOS read through *(2027-01-01)*
      (`crates/backend-macos`, the macOS halves of `shellkit` and
      `system`). Found and put right, type-checked for macOS but not run
      on a Mac:
  - An event for a window no longer watched was read through a pointer
    to what was freed: macOS is given a number now.
  - The loops of the window manager and the shell, and the threads that
    look again and again, kept everything AppKit lent them: each turn has
    a pool of its own.
  - What another program answers is known for an element, a place or a
    size before it is read as one; the networks' watch left a source
    behind at each change; the media keys panicked in a development build.
- [ ] **person, M** The same seen on a Mac: `cargo test -p gevrek-macos`
      (its `observer` test), a program closed while it hangs, the media
      keys, and the memory of `gevrek-wm` and `gevrek-shell` after a day.
- [ ] **person, M** A window whose program hangs does not hold the keys up
      for seconds; a parked window whose program is slow comes back.
- [ ] **person, M** The location question answered for Gevrek, then the
      networks in the control centre; whether the shell is asked for
      Accessibility and Screen Recording again when run from the bundle.
- [ ] **person, M** The studio's Default applications: a browser picked
      is asked for by macOS and then opens links; a picture viewer picked
      for `public.png` opens PNG files.
- The launcher (section 2g) on macOS:
  - [ ] **M** What needs a permission gevrek does not ask for yet, decided
        and built together: snippets while one types, a modifier pressed
        twice and Caps Lock as four keys, menu items and tabs.
  - [ ] **M** Formatted text put back on the clipboard, `copies_not_from`.
  - [ ] **M** "Open with…", and `uninstall`, with the files a program
        leaves behind, as Switchblade does there.
  - [ ] **M** The colour picker.
  - [ ] **M** `gevrek links`: macOS hands addresses only to an application
        in a bundle.
- [ ] **M** macOS in the release workflow: built, signed with a Developer
      ID and notarized on a macOS runner (the secrets are the person's).
- [ ] **person** What plays on macOS: MediaRemote answers only Apple's
      programs since 15.4; the way round gets past a check rather than
      using an interface. Whether gevrek should is the person's decision.

## 5. Waiting for the person

- [ ] **person** The check scripts brought back (`tests/desktop` above
      all), from wherever the private tree is; they stay out of the public
      repository (`.git/info/exclude`). Decided: whether they stay private
      (the CI step for the nested checks does nothing without
      `tests/nested/checks.py`).
- [ ] **person** The workflows on GitHub run once with the actions at
      their current versions (checkout 7, upload-artifact 7,
      download-artifact 8, the Pages actions).
- [ ] **person** The web page (`site/index.html`) looked at in a browser
      before it is published.
- [ ] **person** What the studio lacks for configuring gevrek through it
      alone; then a week of doing only that.

## 6. Proposals

Nothing here is decided; move one up when it is wanted.

- **0.7.0 for people:** a release once section 1 is seen and the tour is
  whole; what changed written once, for the site and the release's text.
- **Getting it to people:** the Windows programs signed (a certificate:
  the person's decision and cost); winget, Scoop, the AUR
  (`packaging/arch`); updates on Linux told of where the package did not
  come from a repository; a page that shows gevrek moving.
- **The studio as the only way in:** every setting reachable from a page
  (a test that walks the schema); a configuration brought over from
  komorebi, GlazeWM, Hyprland or niri.
- **A complete desktop:** `CAPABILITY_MATRIX.md` for the desktop's other
  parts (panel, notifications, control centre, lock, login, sharing), a
  column per system; what Windows lacks beside Linux in the control
  centre (what plays by name, power profiles, recording); the interface
  in other languages; screen readers seen with a real one on each system.
- **Motion without flicker on Windows:** the Slide and Scale exits, and
  windows moved by a layout change, use a picture of the window.
- **Kept an eye on:** what a still gevrek costs, written down at each
  release with a check that fails when it grows; `ubuntu-latest` moving
  to Ubuntu 26.

---

## Found on the way

- **W** The CI's Windows job failed once (run 48434548482, on `6f09453`,
  which changed only `Cargo.lock`) at
  `zones::windows::tests::recent_files_and_downloads_are_told_whole_from_folders_of_the_tests_own`:
  "not told in time" after 20 seconds, with the folder's first listing
  told. It passed on the runs before; to be run again on Windows, and
  made to wait on what it waits for if it fails there too.

## Log

| When | Where | What | State |
|---|---|---|---|
| 2026-12-09 | Windows 11 | The roadmap rewritten from scratch for going on from Linux: how to work there (section 0), what is built and not seen on a Linux desktop (section 1), what to build next (section 2). The old one is in git at `bcd9b6e` | Tests and clippy pass on Windows and in WSL. `bcd9b6e` not pushed |
| 2026-12-10 | Fedora | Layout settings for every workspace (`desktop.layouts`, schema 28), a workspace's own as overrides; Linux, Windows and macOS sides checked; item 1a ticked | Tests and clippy pass natively; Windows and macOS type-checked |
| 2026-12-10 | Fedora | Copies of a panel module (`clock#2`, `custom#mail`) with their own looks and settings (`copies`), in the shell's shared code for Linux and Windows and in the studio; item 2a.1 ticked | Tests and clippy pass natively and for Windows; macOS type-checked |
| 2026-12-10 | Fedora | The studio's Default applications page: the common kinds and every type, chosen in `mimeapps.list` on Linux, through Windows' own chooser on Windows (it lets no program set a default), through LaunchServices on macOS; items in 1e, 3 and 4 | Tests and clippy pass natively; Windows and macOS type-checked and linted |
| 2026-12-29 | Windows 11 | Faults found while the engine was compared with another writing of it, in `crates/engine`. A window that was out of sight stayed so on a workspace that is shown: a tab behind another that was made to float (alone, or with its whole workspace), the next tab of a group whose front one was moved away, a tab that took the keyboard, a floating window that joined a group, a window a graph or a scratchpad gave to the workspace, a floating window of a display that came back. `focus_next` left two tabs of a group in sight; `focus_direction` could give the keyboard to a tab behind another; a refused `focus_monitor_workspace` changed the display worked on; tiling one window where all have to float took its place on top and among the others; a workspace made by a command where the configuration gives the display none had the built-in borders and tab strip | Each held by a test; the runs of chance look at what is in sight now (2040 runs clean). Tests and clippy pass on Windows; not seen on a running desktop |
| 2026-12-30 | Windows 11 | The launcher, with ideas from Switchblade: answers (sums, units, times), links with a web search as the last line, short names, `/` for what can be typed, commands without the `>`, order by how lately and by what was chosen for the same letters, a dot under what is open; `desktop.shell.launcher` with its card in the studio | The tests of the shell, model, studio and the crates beside them pass on Windows, and clippy; the shell's tests and clippy pass in WSL; macOS type-checked. Not seen on a running desktop |
| 2027-01-01 | Windows 11 | The launcher's tools, after Switchblade's, in a crate of their own (`crates/launch`): files, emoji, snippets and their import, notes, scripts, timers, calendars and contacts, window places and layouts, programs and ports, folder sizes, machines, projects, bookmarks, system settings, colours, dates and the like, and what other machines are asked (money, weather, words, shares, speed); copied texts by kind, kept and forgotten; slips of the finger; pasting at once; the shell's actions among the commands | Tests and clippy pass on Windows and in WSL; macOS type-checked. Not seen on a running desktop |
| 2027-01-01 | Windows 11 | The rest of the launcher's tools, but for what 2c still lists: the command `launcher` (a key for any line), `gevrek launcher`, `ask`, `mcp`, `open` and `links`; snippets while one types; copied pictures, looks (Windows) and a history that lasts; words and QR codes off the screen, a colour picker; sound and bluetooth devices; menu items, tabs and taking programs off (Windows); pictures of the screen, GIFs, how busy the machine is; extensions; names without accents and as they sound (`crates/letters`); a compact and a private launcher, previews, the rest of a name; a key pressed twice, Caps Lock as four keys; confetti | Tests and clippy pass on Windows and in WSL; macOS type-checked. Not seen on a running desktop |
| 2027-01-01 | Windows 11 | Section 2f (status, the Space layout and terminals, with beacon) from a look through ratspace; its 1.4: `gevrek status`, `status.changed`, `statuses` in the state | Tests and clippy pass on Windows; clippy passes in WSL for the crates touched and what stands on them, and the process lookup is tested there. macOS type-checked. Not seen on a running desktop. |
| 2027-01-01 | Windows 11 | 2f, 1.5: the panel's module `programs` and its list; `gevrek status` in a shell of beacon's | Drawn to pictures, not seen on a running desktop |
| 2027-01-01 | Windows 11 | 2f, 1.6: `gevrek shell next_waiting`, Super+Shift+N | Its steps are tested; not seen on a running desktop |
| 2027-01-01 | Windows 11 | 2f, 1.7: `gevrek confirm` | 1.4 to 1.7 were tried on Linux (WSL, `--backend headless`) with the real shell and terminals; that found a status of a workspace out of sight not asking for attention, mended. Not seen on Windows |
| 2027-01-01 | Windows 11 | 2f's 1.4 to 1.7 and the launcher's tools are on `main` together (`d8ce360`); what is left of the launcher written down as section 2g, macOS' part of it in section 4 | Only this file changed |
| 2027-01-01 | Windows 11 | 2f, 1.8: beacon's sessions in the launcher (`beacon work`), also by a key | Tests and clippy pass on Windows and in WSL; macOS type-checked. Tried on Linux (WSL, `--backend headless`) with a stand-in for beacon. Not seen with beacon's own windows |
