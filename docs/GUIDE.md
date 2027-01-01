# Using gevrek

Running it, the command line, the configuration, the look, gestures, the
settings that only one system has, and installing a build. For what gevrek
is and how to build it, see the [README](../README.md); for the Linux
session, [LINUX.md](LINUX.md).

## Run

**Linux.** As a 1920x1080 window inside the current Wayland or X11 session,
with the bar, the editor, the list of shortcuts and a terminal in it:

```sh
scripts/run-nested.sh
```

or directly, also on the hardware from a text console:

```sh
target/release/gevrek-wl -- foot
```

The `gevrek` commands below are the same on Linux (`target/release/gevrek`
in place of `target\release\gevrek.exe`). A few act on what only Windows has;
`gevrek capabilities` lists what the running backend offers.

**Windows.** From the repository:

```powershell
target\release\gevrek.exe start all
target\release\gevrek.exe status
target\release\gevrek.exe health
target\release\gevrek.exe state
target\release\gevrek.exe focus-last
target\release\gevrek.exe focus-window class:WindowsTerminal
target\release\gevrek.exe float-window class:Dialog
target\release\gevrek.exe center-window tag:scratch
target\release\gevrek.exe toggle-fullscreen-window tag:presentation
target\release\gevrek.exe toggle-pseudotile-window class:WindowsTerminal
target\release\gevrek.exe tag-toggle-window tag:communication urgent
target\release\gevrek.exe move-window-to-and-follow tag:communication name:work
target\release\gevrek.exe move-window tag:scratch 120 80
target\release\gevrek.exe resize-window tag:scratch 900 600
target\release\gevrek.exe focus-monitor next
target\release\gevrek.exe move-workspace-to-monitor 1
target\release\gevrek.exe swap-active-workspaces name:Secondary
target\release\gevrek.exe move-to name:web
target\release\gevrek.exe move-to-and-follow name:web
target\release\gevrek.exe workspace-rename name:web research
target\release\gevrek.exe float
target\release\gevrek.exe center
target\release\gevrek.exe pin
target\release\gevrek.exe tag-clear
```

**macOS.** Built and installed as an application
([packaging/macos/README.txt](../packaging/macos/README.txt) has the
whole of it, with the permission macOS asks for):

```sh
packaging/macos/build-app.sh
packaging/macos/install.sh
gevrek start wm
```

The `gevrek` commands are the same there too.

### The first start: the welcome and the tutorial

The first time gevrek runs for you (no configuration of your own yet),
your windows stay where they are: every workspace floats, and a welcome
opens. It asks for the layout to begin with, the look, where the panel
is and the key gevrek's shortcuts are held with (Super or Alt), and
offers the tour. Nothing is written until you say so there; "Later"
leaves everything as it was, and the welcome comes again at the next
start.

The tour is eight short lessons, about a quarter of an hour: windows
that arrange themselves, going from window to window, moving one,
workspaces, the launcher, giving a window more room, gevrek studio, and
where everything is. It runs on practice windows of its own, on
workspaces of its own (`Tutorial`, and `Tutorial 2` for the lesson on
workspaces): nothing of yours is moved, and both are gone when it ends.
A card at the foot of the display says each step with the keys *your*
configuration has for it, waits until it is done (by a key, the pointer
or any other way), offers to show it after a while, and can be left at
any step and taken up again there.

After the tour come twelve lessons that are each taken by themselves:
layouts and the scrolling strip, tabs, floating windows, several displays,
scratchpads, the panel's messages and pictures of the screen, the pointer
and the touchpad, the settings' pages, the automation graph, locking and
switching off, gevrek from a terminal, and what to do when something goes
wrong. `gevrek tutorial` (or "Go on with the tutorial" on gevrek studio's
first page) offers the next one that was not taken yet. A lesson that
needs what the machine has not got (a second display) is shown there and
not done. Every lesson with its steps and keys is written out in
[TUTORIAL.md](TUTORIAL.md), a page made from the lessons themselves.

| | |
|---|---|
| `gevrek tutorial` | Begin the tutorial, or go on where it was left (also `Super`+`F2`, and in the launcher after a `>`) |
| `gevrek tutorial list` | The lessons by their names, those you finished with an x |
| `gevrek tutorial scratchpads` | One lesson, by its name (also in gevrek studio's list "Every lesson", and in place of one that is being taken) |
| `gevrek tutorial next`, `back`, `leave` | The card's buttons, from a terminal |
| `gevrek tutorial welcome` | The welcome again |
| `gevrek shell keys_page` | Your own keys on one page, to read or to print: it opens in the browser (also at the tour's end, in gevrek studio under "Learn gevrek", and in the launcher after a `>`) |

What a lesson needs and your configuration may not have (a scratchpad, two
keys) it has for its own time only: none of it is written into your
configuration, and it is gone when the lesson is. While a step is about a
page of gevrek studio, the studio rings that page in its list.

`GEVREK_NO_WELCOME` (set to anything) keeps the welcome away, for
machines that are set up by a script.

`start all` starts the window manager and, when it is beside
`gevrek.exe`, the shell (`gevrek-shell`: the panel and what belongs to
it). The settings program, gevrek studio, is not started with them: open
it when you want to change something, from the launcher's row of buttons
or with `gevrek start editor`. The shell can be started and stopped by its name
(`gevrek start shell`, `gevrek stop shell`); `status` lists it, and `stop
all` stops it with the rest.

Stop all components cleanly with:

```powershell
target\release\gevrek.exe stop all
```

`stop all` also discovers matching gevrek processes when a PID file is stale or
missing, applies bounded graceful-shutdown deadlines, and force-stops any
component that does not exit.

To have gevrek started when you sign in to Windows:

```powershell
target\release\gevrek.exe enable-autostart     # disable-autostart undoes it
target\release\gevrek.exe autostart-status
```

This makes a scheduled task (`\gevrek\autostart` in Task Scheduler, where
it can be seen and switched off) that runs `gevrek start all` at your
sign-in, as you and without raised rights. Where tasks are refused (a
policy can forbid them) a script in the Startup folder is written instead,
and the command says so. An autostart script from an earlier version is
replaced by the task.

The WM listens on a **local endpoint only your own programs can open**: a
Unix socket on Linux (`$XDG_RUNTIME_DIR/gevrek/main.sock`), a named pipe on
Windows. Every gevrek program finds it by itself. `--address` chooses
another: `local:<instance>` for a second gevrek on the same machine
(`GEVREK_INSTANCE=<instance>` does the same for every program started with
it), or `ip:port` for TCP, which any program of any user on the machine can
then connect to:

```powershell
target\release\gevrek.exe --address 127.0.0.1:57651 start all
```

The configuration is `config.json` in gevrek's configuration folder
(`~/.config/gevrek` on Linux, `%APPDATA%\gevrek` on Windows;
`gevrek config-path` prints the file). `--config <file>` on `gevrek-wm`,
`gevrek-wl` names another (`gevrek-studio --file <file>` edits one). Saving keeps the previous
file as a backup in gevrek's state folder. A file written by a newer gevrek
loads in an older one: what the older one does not know is kept and written
back, and reported as a warning. [SYNC.md](SYNC.md) says which files may go
into a repository to have the same settings on several machines.

Studio starts in **Simple** on Overview and remembers your last explicit
mode choice. Links to specific settings and scripts open the full editor.
Pick a layout from the diagrams, or open **Workspaces and layout** for all twelve and
the gaps between windows. The default applies only to workspaces without
their own layout. **Reset layout** restores just that default.

In **Panels**, choose a panel and click a diagram to move it to the top,
bottom, left or right edge. Adjust its size and appearance or edit pins.
Switch to **Advanced** for panel modules, individual workspaces, rules, automation,
the raw configuration and the full set of controls. Both views edit the
same draft and share Undo. Switching views doesn't apply or discard edits.
In a narrow window the switch sits above the page list. **Ctrl+K** searches
both views. Press **Enter** to open the first match. A setting opens in
Advanced so you can see its surrounding controls.

### Panel, window and motion presets

Each preset is a single edit. Undo restores the previous settings.
You can fine-tune the individual controls in Advanced after choosing a preset.

- **Panels** offers Slate, Lagoon, Dusk and Paper. Changing the style keeps
  your modules, pins, screen edge and display assignments.
- **Appearance** offers Crisp, Soft, Halo and Aurora. Click either sample
  window to move focus between them and compare borders, shadows and glow.
- **Animations** offers Quick, Smooth, Spring and Bounce. The curves show
  how fast each transition moves. Presets preserve your speed, individual
  animation switches and Reduce motion setting.

![Panel styles and screen edges in Studio](../site/img/studio-panels.png)

### Monitor actions

Monitor actions accept `primary`, a zero-based index, `name:<display name>`,
`next`, or `previous`. Two displays of one model have a number each in
their names (`Monitor ACM2702 (2)`, as `gevrek state` shows them); the name
without the number means each of them. The same selectors and actions are available in
advanced bindings, gestures, and the editor Command Center.
`move-to` is the silent variant: it keeps the current workspace visible.
`move-to-and-follow` switches to the destination with the moved window.
`workspace-rename` gives an existing selected workspace another title: what
its tab, the overview and the settings show of it. The name it is known by to
keys and rules stays, so nothing that names it has to follow; a workspace is
found by either (`name:1` and `name:research` mean the same one after
`workspace-rename name:1 research`). From the command line the title lasts
while gevrek runs; given from a panel's tab or in gevrek-studio it is written
into the configuration, for that display alone or for every display.

Each display has workspaces of its own. A workspace written down for every
display (`"monitor": "Any"`) is one on each of them. A display can have an
entry of its own for the same `name`, with another `title`, another layout, or
`enabled` off (it does not have it); on that display its own entry counts. A
workspace that is opened while gevrek runs and is not written down takes the
number of its place, is laid out as the display's others are, and goes when
it is left empty.
`float`/`tile` and `pin`/`unpin` are idempotent alternatives to the toggle
commands. `center` promotes a tiled window to floating before centering it in
the monitor work area; `raise` and `lower` adjust its Windows Z-order.

### Sharing the screen on Linux

A program asks for the screen through the portal, and you choose a display or a
window. What it is shown can be changed while it runs, without asking in that
program again: **Show something else** in the privacy mark's menu (or the other
button on the mark *sharing*), **Share something else** in the launcher, or
`gevrek shell share_other`, which a key can have as well. Where several things
are shared, Tab goes from one to the next. With `share_card_buffers` a display
can only be changed for another display.

`gevrek virtual-display add 1280x720 --name TV` makes a display that is only in
memory: it has workspaces, a panel and a place beside the others like any
display, and nobody sees it but whoever it is shared with. Put the windows there
that others may see, and share that one. `gevrek virtual-display remove TV` takes
it away, and its windows come back; without a name it is the one that was added
last. In `desktop.outputs` it can have a mode, a place and a scale under its
name. The pointer can go there too. In a binding it is
`{ "command": "virtual_display", "change": { "do": "add", "name": "TV" } }`.

### Programs in a sandbox on Linux

A program in a sandbox (Flatpak) has its windows, its keyboard and the clipboard
like any other. It is not offered what reaches beyond its own windows: pictures
of the screen, made-up keys and pointers, what others copied while it was not in
use, the windows of others, panels, the lock screen and the set-up of the
displays. What it needs of that it can ask the portal for, which asks you. An
application that is to have it all the same is named in the configuration, and
has it from its next start:

```json
"platform": { "wayland": { "trusted_sandboxes": ["org.example.ClipboardManager"] } }
```

This holds for programs that speak Wayland. One that uses X11 sees what every X11
program sees.

## Configuration workflow

When no `config.json` exists, the WM starts with the built-in example Aurora
(see "Look" below) without creating a file: Dwindle tiling, workspaces 1 to 4
(5 to 9 come when they are used), the bar, and the standard keys below. Every
manageable window becomes managed by default: windows that already exist when
the WM starts are adopted into their monitor's active workspace (set
`desktop.manage_existing_on_startup: false` to leave them in place instead),
and newly created windows are tiled unless a rule floats or routes them.
On Omarchy, the terminals its tools open for a moment float without a rule
(set `desktop.float_omarchy_windows: false`, or in the studio Rules, under
Advanced, to have them tiled).
The automation graph remains the customization
layer — a graph is not required for basic tiling.

When the focused window closes, the window used before it on the same
workspace gets the focus (`desktop.focus.focus_next_on_close`, on by
default). Left to itself, Windows hands the focus to the next window in its
own order, which with several displays is often one on another display.

Movements follow one of eight curves (`desktop.animations.<channel>.curve`):
six easings and two springs (`spring`, `spring_bouncy`). A spring that
interrupts a movement still under way goes on at the speed the window has at
that moment, so a window caught halfway swings round to its new place; the
easing curves start every movement from rest.
`desktop.animations.reduce_motion` leaves out everything that moves across
the screen (windows and workspaces are in their places at once); a border
changing colour and a window fading still do.

Movements follow the display: one step for each picture it shows, at 60, 120
or 144 Hz alike. On Windows `desktop.animations.fps` (30 to 240) asks for
fewer, in whole pictures of the display; a 60 that an older gevrek wrote as
its default is dropped when the file is loaded.

The editor's **Configure** page edits focus behavior, global appearance,
animation curves with a live preview and live scheduler status, monitor/workspace
profiles (including per-edge reserved areas, persistent master position and
new-window placement, and Dwindle split policy), typed global key
and mouse bindings, named special-workspace/scratchpad profiles, and ordered
multi-condition window rules. A tiled window dragged with Shift held onto
another tile trades places with the window there, and both stay tiles: while
it is dragged, the tile it would trade with is filled and every tile of the
layout is outlined (the layout's own tiles, in the room the panels leave). A
plain drag of a tiled window puts it back into its tile. This is set under
`desktop.tile_swap` (on or off, the key, whether the tiles are shown, their
colour), on the studio's page Swapping tiles. Until schema 29 there were snap
zones instead, rectangles of their own whatever the layout, into which a
dropped window was taken out of the tiling and floated; a file from before
keeps what applies of their settings (`desktop.snap_zones.behavior`: on or
off, the key, the preview) as `desktop.tile_swap`, and loses the rest and the
keys that ran their commands.
`Win+F1` (the `shortcuts` command) opens a list of the current key
assignments; `gevrek start` writes each component's log next to its pid file
(`%LOCALAPPDATA%\gevrek\wm.log`). Scratchpads support safe structured launches,
title/class/executable/path matching, active/primary/indexed/named monitor
placement, percentage sizing, seven anchor positions, and optional
focus-loss hiding.
Schema-v7 advanced bindings add press, release, native repeat, configurable
long-press, mouse-button and wheel triggers, named modal submaps, and explicit
consume/pass-through behavior. The editor groups bindings by submap and can
record a keyboard or mouse input directly into a binding.
Schema-v12 gesture profiles map exact two- through five-finger directional
swipes to the same typed actions. The Configure page reports whether compatible
Precision Touchpad hardware is available, shows live recognition progress, and
edits finger count, direction, travel threshold, axis lock, idle timeout, and
action parameters. gevrek observes raw touch contacts without changing Windows
touchpad settings, so an existing Windows gesture assigned to the same motion
may also run.
Schema-v8 monitor and workspace policies reserve usable pixels for docks and
bars, persist master placement on any edge, and choose whether new master-layout
windows append, become master, or enter after the focused tile. The effective
usable area and policies are visible in the editor, CLI state, and overlay.
Schema-v13 workspace lifecycle policies distinguish persistent workspaces from
lazy profiles. Persistent and default workspaces exist at startup; other named
workspaces are created on first switch and removed after they become inactive
and empty. An optional structured **created empty** launch can start a program
the first time the user switches to a newly created workspace. Moving a window
to a new workspace does not run that launch. Workspace names and active
selection survive configuration reloads even when lazy profiles change ring
positions.
Rules can be static or dynamic, match workspace names/indices and normalized
window tags, and apply/revoke runtime state when a window title or state
changes. Rule effects include pixel/percent work-area positioning and sizing,
centering, workspace/state changes, opacity, tags, and native border, caption,
backdrop, and corner decoration overrides. The editor's Command Center and
Windows and Workspace inspectors consume authoritative all-workspace WM state,
including windows on inactive workspaces, active-workspace identity,
tiled/floating placement, effective tags, matched rules, opacity, dimming,
shadows, and live effects reported by IPC.
**Apply configuration** validates, persists, and hot-reloads the entire
versioned configuration atomically. The graph remains available as the
lower-level automation surface: canvas changes sync as a draft, and **Push**
applies that graph. **Save** and **Load** operate on the editor's `--config`
path.

The editor's **Examples** menu and the studio's Overview page ("Start from
an example") offer the same eighteen built-in, loadable starters. Four are
looks (Aurora, Focus Stage, Neon Grid, Paper); the others cover Dwindle,
master-stack, multi-monitor routing and workspace movement,
dynamic geometry and
decorations, tag workflows, a terminal scratchpad, presentation and gaming
modes, media, accessibility, automation graphs, and a minimal monocle setup.
Advanced Binding Lab demonstrates every input
trigger, mouse bindings, pass-through behavior, a modal resize submap, and
three- and four-finger workspace/overview gestures.
Loading a starter creates an editable working copy; it does not modify the
built-in template or change the running desktop. Use **Load and run** on an
example card to validate, save, and apply its complete configuration
immediately. After using **Load editable copy**, use **Run this starter** on
the Home page (or **Apply configuration**) when the draft is ready. Running
examples requires the WM connection indicator to be online.

### Layout settings for every workspace

Click the panel's layout diagram to see the twelve arrangements. Move with
the arrow keys, use Home or End to jump to the first or last layout, and
press Enter or Space to select. Escape closes the picker without a change.

![Window layout picker with Grid selected](../site/img/layout-picker.png)

Grid adapts to the usable display area. It stacks two windows on a portrait
screen and can fit three side by side on an ultrawide. With seven windows
on a typical landscape display the rows hold three, two and two windows.
Rows and Columns distribute leftover pixels across the whole layout.


**Space** is a canvas larger than the display. Every window has a place and a
size of its own on it, and the display shows a part of it at full size. A
window that opens gets the nearest free room beside the one with the
keyboard, and no other window moves. The view follows the keyboard: the keys
that focus a window in a direction go to whatever lies that way, in view or
not. A window dragged with the mouse stays where it is let go, one resized
keeps its size, and the keys that swap two windows have them trade places.
Places are kept while a window is minimised or floating, while the workspace
has another layout, and when gevrek is started again while the windows stay
open. On Windows a window that reaches past its display's edge is cut there,
with its border and its tabs, so that nothing of it is seen on the display
beside; it has no round corners and no shadow meanwhile. With `desktop.platform.windows.cut_columns_at_displays` off
it is hidden until all of it is in view. Both are so for Scrolling too.

Super+O on a space goes far enough away to see all of it: a live picture of
every window, those out of view included, each where the window really is.
The arrow keys and the mouse choose one, and the view goes to it; Escape or
Super+O leaves the view where it was. A picture that is dragged takes its
window along on the canvas, and the ground that is dragged moves the whole.
The wheel goes nearer and further around the pointer, as do the keys `=` and
`-` around the chosen window; `0` shows all of it again. Near enough, the
display is there, at full size. A window that floats is dragged as well: it is
on the display where it was let go of, and keeps its size.

With `desktop.layouts.space.stays_far` a space stays as Super+O shows it, with
no key pressed, and each workspace is as you left it when you come back. A press
on a picture, Enter, the wheel turned near enough, or anything else that gives a
window the keyboard goes to it at full size; Super+O or a press on the empty
desktop goes far away again. The pictures are live, but what is typed and
clicked goes to a window only at full size: Windows lets no program be used
smaller than it is. The view stays while you work on another display. One
display at a time shows a space so: of two, the one with the keyboard. This is
for Windows; elsewhere the setting does nothing yet.

The edges of a window that is let go of near to another's meet them, at full
size and from far away (`desktop.layouts.space.snap`: from how many pixels
away, 16 by itself, 0 for not at all). `gevrek tidy-space`, or `T` from far
away, puts the windows in even rows, none on another, each about where it
stood.

While a window of a space is out of view, or partly, a small map of the canvas
is in the bottom right corner of its display: the windows, the one in use in
the accent's colour, and a frame around the part in view. A press on a window
there goes to it. `desktop.shell.space_map` says when it is shown (`shown`:
`needed`, `always` or `never`), in which `corner`, and how wide it is at most
(`width`). From far away it is not shown: the space is its own map then. The
panel's module `map` (add it in the studio's "Panels") is the same on a panel.

`desktop.layouts` holds what every workspace has: the layout of a workspace
that names none, the gaps (`gaps_in`, `gaps_out`), whether a new window gets
a container of its own (`window_container_behaviour`), and each layout's own
settings, one section per layout: `master` (ratio, count, position, where a
new window goes), `centered`, `ultrawide`, `dwindle` (direction, kept splits,
the first split's share), `bsp` and `spiral` (the share kept at a split),
`columns` and `rows` (sizes by place) and `scrolling` (a new column's width,
sizes by place; under `Space` the width of a new window). The studio shows them first on **Workspaces and layout**.

```json
"layouts": {
  "layout": "Dwindle",
  "gaps_in": 8,
  "gaps_out": 12,
  "master": { "ratio": 0.6, "count": 1, "position": "Left" },
  "dwindle": { "ratio": 0.55 }
}
```

A workspace's entry in `desktop.workspaces` overrides any of them for that
workspace alone: `layout`, `gaps_in`, `gaps_out`,
`window_container_behaviour`, `master_ratio`, `master_count`,
`master_position`, `new_window_placement`, `dwindle_direction`,
`dwindle_preserve_split`, and parts of `sizes`. What it leaves out comes
from `desktop.layouts`, from the section of the layout the workspace has
at the moment: a workspace switched from Master-Stack to Dwindle takes
Dwindle's ratio unless it sets `master_ratio` itself. Toggling monocle on and
off keeps the ratio as it was.

A file from before (schema 27 and older) is read as it was meant: what every
workspace had the same of (the layout, the gaps) moves to `desktop.layouts`,
and a workspace's value that was only the old default is dropped, so the
workspace follows `desktop.layouts` from then on. The file itself changes
only when it is saved.

## Look: effects, the bar, the examples

**Drawn effects** (`desktop.appearance.effects`, Configure page, "Global
appearance", "Drawn effects"). gevrek draws them itself around and over every
bordered window, so they look the same on every program:

| Effect | What it is | Settings |
|---|---|---|
| Shadow | a soft shadow under every window | size, offset, colour, strength for the focused and for the other windows |
| Glow | a light around the window in the border's colour (or its own) | size, colour, strength for the focused and for the other windows |
| Gradient border | the border runs from its colour into a second one; around the focused window it can turn | the second colours, direction, seconds for one turn (0: still) |
| Tint | a veil of colour over the windows that are not focused | colour, strength for the other windows and for the focused one |

All are off by default and need "Draw gevrek borders" on (a border of
opacity 0 gives the effects without a visible border). They are drawn on
Windows and on Linux.
A turning gradient costs a few percent of one processor core while it turns;
the rest costs nothing while nothing changes.

**The panels** (`desktop.shell.panels`, the studio's "Panels" page; drawn
by `gevrek-shell` on Linux and on Windows, by the same code). A list: one
strip along the top of every monitor where nothing else is set, and as
many more as you add. Each panel has:

- an `id` it is known by (`main`), and a `name` to read;
- the displays it is on: `on: all` (but those `not_on` names), `primary`,
  or `only` (those `only_on` names);
- its `edge` (`top`, `bottom`, `left`, `right`), its thickness (`height`),
  the room around it, its look (`style`, colours, corners, `blur`);
- what stands on it: three lists, `left`, `centre` and `right`, of
  `launcher`, `workspaces`, `layout`, `title`, `taskbar`, `tray`, `clock`,
  `stats`, `notifications`, `power`, `sound`, `brightness`, `battery`,
  `network`, `keyboard`, `control_centre`, `media` (what is playing),
  `load` (processor and memory), `gpu` (the graphics card: how busy, how
  full its memory and, on Linux, how warm), `remote_windows` (windows of
  other machines, to be shown here and hidden: [REMOTE.md](REMOTE.md)),
  `programs` (what programs are doing, below), `map` (a space's canvas, below),
  `custom` (words of your own,
  or the first line a program of yours writes: the panel's `custom`),
  `spacer` and `separator`; a module more than once as a copy (below);
- `hide`: `never`, `always` (out of sight until the pointer comes to its
  edge of the display), `covered` (out of sight while a window lies
  where it stands) or `occupied` (in sight on an empty workspace, out of
  sight once it has a window). A panel that hides stands at the display's very edge
  and keeps no room;
- `apple_notch` (on unless it is switched off): on a display with a
  camera housing at its top (the notch of Apple's laptops, on Linux) the
  first panel at the top is as high as the notch and reaches from side to
  side, whatever its `height`, `margin`, `width` and `fit` say, and
  nothing on it is under the camera: its middle stands after it. Switched
  off, the panel stands below the notch as it is set. Windows never lie
  beside the notch, and over a fullscreen one it is black there. The
  studio shows the setting where a display has a notch;
- `side_text`, for a panel down a side: `rotated` (words turned a
  quarter and read from the top down, each as long as it is), `stacked`
  (upright and short under each sign) or `signs` (no words).

**The layout.** The `layout` module is the layout's sign alone; with
`layout_text: true` the layout's name stands beside it.

**Text.** A panel's `font` (a font family's name, as `Inter`; empty: the
font the appearance has for panels) and `text_size` (50 to 200 percent)
are for all its modules. A module can have its own under `looks`: a
`font`, and a `size` in percent of the panel's. A font is named with its
weight where that is not the ordinary one (`Inter SemiBold`), or by its file
(`/home/me/fonts/Mine.ttf`), which need not be installed. In the studio both
are on the panel's page, in the card "Text"; look for `inter` there and its
weights are listed:

  ```json
  "text_size": 110,
  "looks": { "workspaces": { "font": "JetBrains Mono", "size": 120 } }
  ```

**Copies of a module.** A module can stand on a panel more than once,
each with settings of its own: the copy is written with `#` and a suffix
of small letters, digits or `-` (`clock#2`, `custom#mail`). It has its own
look under `looks` by its whole name, and its own settings under
`copies`; what a copy does not set is the panel's:

  ```json
  "right": ["clock#date", "clock", "custom", "custom#mail"],
  "clock_format": "%H:%M",
  "copies": {
    "clock#date": { "clock_format": "%A %d %B" },
    "custom#mail": { "custom": { "command": ["mail-count"], "every_seconds": 60 } }
  },
  "looks": { "clock#date": { "size": 90 } }
  ```

A copy of the clock takes `clock_format`, one of `custom` takes `custom`
(each copy's program is asked on its own); a copy of any other module
takes a look of its own. In the studio a clock or a `custom` on the panel
offers its next copy ("Clock 2") among the modules not on it.

**A program that keeps running.** With `live` the module's program is
started once, and every line it writes is what the module shows from then
on, instead of being asked again every so often:

  ```json
  "custom": { "command": ["pwsh", "-NoProfile", "-File", "build.ps1"], "live": true }
  ```

A line is words as they are (an empty one shows nothing), or JSON with a
colour and with words for when the pointer rests on it:
`{"text": "Build failed", "colour": "#ff8000", "hint": "2 tests"}`. A press
on the module is written to the program's input as a line: `press`, or
`second` for the other button. (`on_press` starts its program as well.) A
program that writes through a buffer has to empty it after each line. One
that ends is started again, after two seconds at first and later each time,
five minutes at the most; it ends with the shell, and when the panels are
changed.

Two panels at one edge of a display lie side by side, the first of them
at the edge. A file written for `desktop.shell.panel` (one panel, with
what was otherwise on single displays) or for `desktop.bar` is read as
the panels.

On the studio's page the panel that is being set is shown and the others
come on a press; "Add a panel" makes one from a model (a bar along the
top, a dock at the bottom, a rail down the left side), and a panel can be
copied or removed. On the panel itself, the other mouse button where
nothing stands opens the panel's menu: its settings, another edge, hide,
add, remove. From the command line:

  ```
  gevrek panel list
  gevrek panel add rail
  gevrek panel move main bottom
  gevrek panel hide dock on        # or: covered, occupied, off
  gevrek panel remove rail
  ```

**Pinned programs.** A program pinned to the panel has its place on the
taskbar whether it runs or not: a press starts it, and while it runs its
button stands for its windows, in the same place. To pin one, press a
window's button with the other mouse button and choose "Pin to panel"
(the same menu has "Unpin from panel" and "Open another window"; Shift
and a press on a button opens another window too). A program that is no
longer installed keeps its pin, faded with a "?", and works again when it
is installed again.

The buttons are moved by dragging them: a place opens where a button
would go and the others slide aside. A pinned program dragged off the
panel and let go there is unpinned, in a puff; a window's button dragged
among the pinned programs pins its program there. Files, folders,
programs and addresses dragged from another program (a file manager,
Explorer, a browser) and let go on the panel are pinned where a place
opens for them: a program's own file (its desktop entry, its shortcut in
the Start menu, its `.exe`) as the program, a shortcut as what it starts.
"Lock pinned programs", in the menu of a pinned program (or `gevrek pins
lock`), keeps the pins from being dragged anywhere, off the panel or onto
it; the menus still pin and unpin. With less motion asked for (the
desktop's `animations.reduce_motion`), buttons go to their places at
once.

A press on a program's button with several windows lists them; the
wheel over it goes through them. A press on the window in use does
nothing. Each panel's `task_press` changes that: `list` (as said),
`pictures` (the list shows the windows' pictures), `cycle` (a press goes
to the next of the windows) or `minimize` (as `list`, and a press on the
window in use minimizes it). A program started from its pin is shown
starting, its pin lit and dotted, until its window comes (15 seconds at
most).

The buttons have numbers, from 1, pinned programs and the others alike.
`gevrek pins activate 3` goes to the third: a program that does not run
is started, one that runs is shown, and where it is in use already its
next window; `--another` starts another window of it. No key does this
until you bind one (Super+1..9, Super+Ctrl+1..9 and Super+Alt+1..9 go to
and send to workspaces): bind a key to the `pins` command with `activate`
and its number, and while the modifiers of such a key are held every
taskbar shows its buttons' numbers. `gevrek pins keys` gives the
keyboard to the taskbar of the display in use: the arrows go from button
to button, Home and End to the first and the last, Enter presses one
(with Shift, another window), Shift+F10 opens its menu, and Escape, or a
press elsewhere, gives the keyboard back.

A button shows a dot for each of its windows (four at most); the window
in use has a short pill of the accent's colour instead, which slides to
another button when that one's window comes into use. What a program
shows on its button is shown too: a count in its upper corner, how far
along a task is along its lower edge (paused in amber, failed in red, a
moving band while the program does not know), and on Windows the small
picture a program puts over its icon. On Linux programs say this on the
session's bus (Firefox, Thunderbird, Telegram and the Electron programs
do); on Windows gevrek hears what programs tell the taskbar of Windows,
and passes it on, so Windows' own taskbar has it too. A window that asks
for attention (it flashes its taskbar button, or asked for the focus and
was refused) bounces its button three times, then makes it glow until
you go to it; with less motion asked for it only glows. A program that
plays sound has a speaker in its button's upper corner: a press on it
mutes the program, or lets it be heard again. The hint of a button says
all of it in words ("3 new, 40% done, playing sound").

The other button on a program's button opens its menu: the program's own
actions (those its desktop entry names), the files it opened lately (on
Linux the desktop's record, `recently-used.xbel`; on Windows the files
in the Recent folder whose kind it opens), play and pause, next and
previous where the player in use is that program, Mute, and "Close all
windows" where it has several; then the lines for pins and for the
window.

Each display can have pins of its own: turn on the panel's
`pins_per_display`. A display then shows the panel's pins until a pin
is added, taken off or moved there; from that moment it keeps its own
list (`main@DP-2` in the file). "Same pins as the other displays", in a
button's menu or in the studio, makes it show the panel's again.

A panel's `magnify` (in percent; 0, the default, is off) makes the
taskbar's buttons grow under the pointer, those beside it moving aside,
as on a dock. They grow as far as the panel's thickness lets them: give
a panel more height than its buttons (a dock of 56 points, say) for room
to grow. Nothing grows where less motion is asked for.

On the studio's Panels page, the card "Pinned programs" shows the chosen
panel's pins: each moved sooner or later, edited (what it is called, its
picture, the class its windows say where they are not found by
themselves), unpinned; a new one pinned by a program's id, a path or an
address; the list locked. The shell carries the changes out.

A screen reader is told each button of the panel by what its hint says,
and which window is in use.

Each panel shows one list of pins, `pins` (`main` unless another name is
given; panels that name the same list share it; an empty name shows
none), and has `running`, which says where the programs that run and are
not pinned stand: `after_separator` (after the pinned ones, a thin line
between), `after`, `mixed` (among them, wherever you drag them) or
`hidden` (a dock of pinned programs only). The order you drag buttons
into is kept, so it is the same after gevrek starts again.

The pins are kept by the shell in `panel/pins.json` of gevrek's state
folder, which you can edit: an ordered list for each name, each pin an
installed program (`{"kind": "app", "id": "org.mozilla.firefox"}`), a
command (`{"kind": "command", "exec": ["htop"], "windows": {"class":
"htop"}}`), a `file`, a `folder`, a `url` or a `separator`, with an
optional `label` and `icon`. A window is matched to its program by what
it says of itself (on Windows its application user model id, its
program's file; on Linux its application id and the desktop entry's
`StartupWMClass`); where a program's windows say something else, a line
in `mappings` (`{"window": {"app_id": "electron"}, "app":
"md.obsidian.Obsidian"}`) ties them to it. The desktop zones' launchers
are the `main` list's programs. From the command line:

  ```
  gevrek pins list
  gevrek pins add org.mozilla.firefox --at 0
  gevrek pins move org.mozilla.firefox 3
  gevrek pins focused              # the program of the window in use: pinned, or no longer
  gevrek pins open org.mozilla.firefox
  gevrek pins remove org.mozilla.firefox
  gevrek pins add ~/Projects       # a folder; a file, or https://… an address
  gevrek pins lock on              # or: off; nothing: the other of the two
  gevrek pins activate 2           # the second button; --another: another window
  gevrek pins keys                 # the keyboard to the taskbar
  gevrek pins edit org.mozilla.firefox --label Web --icon globe   # empty: the program's own
  gevrek pins reset --list main@DP-2   # a display's own pins forgotten
  ```

(`gevrek pin` and `gevrek unpin` are something else: they keep the window
in use on top of the others.)

A click on a workspace switches to it; a click on the layout opens the
menu of layouts; a click on the clock shows the month; the middle button
on a window's button of the taskbar closes the window. A click on the
panel never takes the keyboard away from the window in use. The mouse
wheel over the panel goes through the workspaces, a notch for each.
What the window manager has to tell (its notices, `gevrek health`) is a
yellow mark on the panel for as long as there is something; a click lists
it. On Linux the icons of programs that run in the background stand
there too (a transitional tray: a press is passed to the program, the
other button opens its menu; it is not a module yet and has no place in
the configuration, see [docs/LINUX.md](LINUX.md)).

On Windows:

- The window manager keeps the panel's room free of the windows it lays
  out, from the configuration, and says where the panel is (top or bottom,
  with or without room around it, inside the edges you reserved); the
  shell puts the panel there, on every display the window manager uses.
  With no panel on the screen the room goes back to the windows. The panel
  is not registered with Windows as an application bar, so a window Windows
  maximizes its own way lies under it: gevrek maximizes its windows itself
  (below), and only a window gevrek does not manage is left so. A window
  gevrek made fullscreen is above the panel while it has the keyboard.
- The panel follows the window manager by its events and is drawn when
  what it shows changes; left alone it uses no processor time to speak of.
- The keys' mode is shown while it is not the usual one.
- `launcher` is a button that opens the launcher (below).
- `notifications` is a bell that opens what gevrek has told (its own
  notifications, not the system's; below), and `power` a button that opens
  the power menu (below).

**Examples.** The editor's Home page lists complete configurations to start
from. Four of them show the look:

| Example | Look |
|---|---|
| Aurora | a gradient border that slowly turns, glow, soft shadows, windows and workspaces that fade; Dwindle |
| Focus Stage | the windows that are not focused are veiled and stand back; Centered master; bar at the bottom |
| Neon Grid | pink-to-yellow border, strong glow, sharp corners, quick animations; Grid |
| Paper | hairline borders, large soft shadows, a light bar; Columns |

Each has the standard keys below and a small automation graph to read and
change. "Load and run" asks before
it replaces the running configuration; the windows that are open go to the
example's first workspace.
Without the editor: `gevrek example` lists them, `gevrek example aurora --apply`
makes one the running configuration, `--out file.json` writes it to a file.

**The standard keys.** The starting configuration and these four examples
share one set of keys. It follows the default keys of the niri compositor,
with Super (the Windows key) held:

| Keys | What happens |
|---|---|
| Super+Shift+/ or Super+F1 | the list of shortcuts |
| Super+O (or Ctrl+Alt+E) | overview |
| Super+Q | close the window |
| Super+T | a terminal |
| Super+arrows or H J K L | focus the window in that direction |
| with Ctrl | move the window in that direction |
| with Shift | focus the monitor in that direction |
| with Shift+Ctrl | move the window to that monitor |
| Super+PageDown / U, Super+PageUp / I, Super+mouse wheel | next / previous workspace |
| with Ctrl | move the window there and follow it |
| Super+1..9, Super+Ctrl+1..9 | workspace by number; move the window there and follow it |
| Super+Alt+1..9 | send the window to that workspace and stay where you are |
| Super+Shift+wheel, Super+Ctrl+Shift+wheel | focus / move the window left and right |
| Super+[ ] , . W | tabs: join the neighbour, leave the tabs, tabs on or off |
| Super+F, Super+Shift+F, Super+M | one window fills the area; fullscreen; maximize |
| Super+C, Super+V | centre the window; floating or tiled |
| Super+A | keep a floating window always on top, or not (one on each workspace) |
| Super+- =, Super+Shift+- = | narrower / wider; lower / taller |
| Super+D or Space, Super+S, Super+N | launcher, control centre, notifications |
| Super+Shift+N | to what waits for you, and back (new configurations have this key) |
| Super+Shift+D | show the desktop, and again the windows |
| Super+Alt+L, Super+Shift+P | lock the screen, displays off (on Windows: the system's own lock screen, and the system's command for the displays) |
| Print, Ctrl+Print, Alt+Print | screenshot of a region, the screen, the window |
| the volume, media and brightness keys | what they say |
| Super+Shift+O | an empty workspace |
| Super+Shift+E | quit the session |
| Super+Escape | take the keys back from a program that asked for all of them (a virtual machine, a nested gevrek), or hand them over again |

**One window large.** Three keys, three sizes:

- Super+F: the workspace shows one window at a time in the room the
  windows have (the monocle layout); the others are behind it.
- Super+M: the window is maximized. It fills the room the windows have on
  its display, beside the panel, and keeps its frame; a tiled window keeps
  its tile and is back in it when the key is pressed again, a floating one
  goes back to where it was. A double press on a window's title bar, the
  box in it and a drag to the top edge do the same on Windows, and the
  same press again undoes it: gevrek takes the window out of Windows' own
  maximizing (which would put it under the panel) and maximizes it this
  way. A maximized window is moved like any other: dragged, by its title
  bar or with the Windows key, it is maximized no longer and goes with
  the pointer; with the Windows key it has the size it had before. A
  program that opens its window maximized gets a window like any other.
  A window without a title bar that Windows has maximized (many games fill
  the display so) is left as it is.
- Super+Shift+F: fullscreen. The window fills the whole display, without
  its frame, over the panel. On Windows it is above the panel while it has
  the keyboard; with another window of that display in front it is among
  the windows, and the panel is seen again.

**The overview of the windows.** Its key (`toggle_expose`) shows the windows
of the workspace small, side by side, each in its own shape and all made
smaller by the same measure, with their titles under them. Press one to go
to it; the arrows and Enter do the same, Escape or a press beside them puts
the overview away. The windows themselves stay as they are: what is shown
are live pictures of them, so no program is resized. It is the same on Linux, where
the compositor draws the pictures itself. How large a
window is shown follows from the room the overview has, not from the window:
one window alone is still shown smaller than it is.

**Showing the desktop** (Super+Shift+D, `gevrek show-desktop`, the command
`show_desktop`). As Win+D on Windows: the windows of the workspace every
display shows go out of sight, and the desktop, with its zones, is seen and
has the keyboard. The same key again brings them back, each where it was and
as it was (a maximized window maximized, the tabs as they were), and the
window that had the keyboard has it again. The windows are not minimized,
only put away as on a change of workspace, so nothing about them changes.
`gevrek show-desktop on` only shows the desktop, `off` only brings the
windows back.

It also ends by itself, with the windows back, as soon as you work with a
window again: when you show another workspace (the windows of the other
displays come back, those of the workspace you leave go with it), when a
window gets the keyboard (a press on its button in the panel, Alt+Tab, a key
that focuses a window, a window brought back from the taskbar), when a new
window opens on a workspace that is shown, and when a display comes or goes.
A new window brings the others back with it, where Windows would show it
alone: here it is laid out among them, and alone it would stand in a part of
an empty-looking workspace. A window that closes meanwhile is forgotten; one
moved to another workspace meanwhile stays out of sight with that workspace.
A scratchpad you call up over the desktop stays as you leave it. While the
desktop is shown, `gevrek state` says so (`desktop_shown` in the state a
client asks for), and the events
`desktop.shown` and `desktop.hidden` (with the `reason` it ended) are told.

**Side by side, once.** `gevrek tile-once` puts the windows that float on the
shown workspace side by side (all of its windows, where tiling is off), and
leaves them floating: nothing keeps them there. They are a grid, or what you
name: `gevrek tile-once columns`. Dialogs and minimized windows stay as they
are. In a binding it is `{ "command": "tile_once" }`.

**Hot corners** (`desktop.hot_corners`; in the studio under *Mouse and
gestures*). The pointer, put into a corner of a display and left there for a
moment (`delay_ms`), runs that corner's command. Every display has its
corners. Unless the configuration says otherwise there is one: the top left
corner shows the overview of the windows. A corner runs once, and again
after the pointer has left it; a pointer that lies in a corner when gevrek
starts does nothing until it has been moved out of it; nothing runs while a mouse button is held or
over a program that fills the display.

The launcher, panels, lock, screenshots, sound, brightness and media are the
shell's to carry out: a binding announces what is wanted (`gevrek log --json`
shows `shell.command`, and `gevrek shell <action>` announces the same from
the command line), and `gevrek-shell` answers. Without it running nothing
does. On Windows it answers the launcher, window switcher, control centre,
notifications, "do not disturb", the power menu, the lock (the system's own lock screen),
"displays off" and the volume and microphone keys so far; the rest (screenshots, brightness,
media, the night light) is not there yet. `gevrek
notify` and `gevrek shell osd` (below) go the same way on both systems.

**The launcher** (`gevrek-shell`; Super+D or Super+Space, `gevrek shell
launcher`, or the `launcher` button of the panel). A field in the middle of
the screen with the keyboard: type a few letters, the arrows move the choice,
Enter carries it out, Escape puts the launcher away, and so does asking for
it a second time. It lists the installed applications with their icons, the
best answer first and among equals the one started often and lately; open
windows whose title answers what is typed, to switch to; and after a `>`
everything gevrek can be told to do that needs nothing said with it. A dot
under an application's icon says that it has a window open.

| Typed | Found |
|---|---|
| `/` | Everything that can be typed first; Enter puts it into the field |
| `@ budget` | Open windows |
| `> overview` | gevrek's commands. Most are found without the `>` too, from three letters on; those that quit gevrek or close something need it |
| `? move a window` | How something is done: your own keys for it, and the lessons about it. Enter does it, or begins the lesson; `?` alone lists all there are |
| `: address` | What was copied lately; `: links`, `: colours`, `: mail`, `: numbers`, `: files`, `: code`, `: pictures` and `: kept` list one kind |
| `2*(3+4)`, `20% off 150` | The answer; Enter copies it |
| `72 f to c`, `5 km in miles` | The same in another unit |
| `3pm pst in est`, `time in tokyo` | The time there |
| `gh smithay` | A link (GitHub's search), opened with the words after its own |

Colours (`#40e0d0`), numbers in another base (`255 in hex`), days (`in 3
weeks`, `2027-03-15 - 2027-01-01`), web tokens, JSON, network ranges and `cron`
lines are answered as well. Answers are worked out on this machine, but for
money (below). A link is opened in the browser, and only when its line is
chosen; what is typed is sent nowhere before that. The
last line offers what was typed to one of the links, Google as it is at
first. So where nothing else answers, Enter searches the web for it.

A tool is asked by its word, with what it is to find after it:

| Typed | What it does |
|---|---|
| `files report` | Files and folders by name; `~/Doc` or `C:\Us` goes on along a path |
| `space ~/Downloads` | What takes the room in a folder, the largest first |
| `emoji party` | Emoji by name; Right has the skin tones |
| `emoji add dog, fire = This is fine` | Up to six emoji in a row, kept under a name (`emoji-combos.json`) and found by it as any emoji is; Right renames and forgets them |
| `text hello world` | The text in another case, style or code; alone, of what was copied last |
| `snip sig` | Snippets. `snip add ;sig My signature` keeps what was copied last, `snip import` takes in those of Raycast (`.json`, and `.rayconfig`, with its password after the file's name), Alfred (`.alfredsnippets`), TextExpander, Espanso (`.yml`), macOS' text replacements or a table (`.csv`). Raycast's quicklinks become links of the launcher |
| `note buy milk`, `notes` | Keeps a note, finds them again (`notes.md` in gevrek's configuration folder) |
| `run` | Scripts of your own, from `scripts` in the same folder |
| `timer 12m tea`, `alarm 7:30`, `remind me to call at 3pm` | Told when it is due; `timers` lists them, `stopwatch` measures |
| `agenda` | What is to come, with the meeting to join: the `.ics` files in `calendars`, and the addresses in the settings |
| `contact ada` | People from the `.vcf` files in `contacts`; their birthdays are in the agenda |
| `window left half` | Puts the window in use there. Asked for again, a half becomes two thirds, then a third; with `"half_again": "displays"` it goes on to the next display on that side instead. `window beside notes` puts another window beside it. `window save work` keeps where all windows stand, `window layout work` puts them there again |
| `quit mail` | Asks every window of a program to close |
| `hide mail`, `show mail` | Minimizes the windows of a program that are in sight, and brings them back. Alone, `hide` has the program in use first |
| `kill`, `port 8080` | Programs that run and what listens on a port, to end one |
| `ssh box`, `project site`, `bookmark rust`, `settings sound` | Machines of `~/.ssh/config`, folders a Visual Studio Code had open, pages of a Chromium browser or Firefox, pages of the system's settings |
| `beacon work` | The sessions of the terminal Beacon (1.0.9 or later), those that wait for you first, found by their names and by what runs in them: goes to the one on show, opens the one that is not, or makes one of that name (with the tabs Beacon's `[[layout]]` of that name has). `gevrek launcher "beacon work" --run` does it with a key. What runs in a pane beside others (`beacon cargo`) can have a window of its own, without bars, which is tiled as any other (Beacon 1.0.15 or later) |
| `workflow site` | Opens a saved workflow (below); `workflow save site` keeps the workspace in use as one |
| `sums` | Answers that were copied lately |
| `menu save` | What the menus of the window in use have (Windows and Linux); on Windows a menu that a program draws itself is listed by its title, and choosing it opens the menu for a moment, reads what is in it and lists that. On Linux programs may have to be let speak first, which the list then offers: it switches the desktop's accessibility on. Programs of GTK 4 do not say what is in a menu that is closed |
| `tabs budget` | Tabs of browsers, the file manager and the terminal, to go to (Windows); on Linux the tabs of every program that says what it has |
| `camera` | The camera's picture, as a mirror shows it. Enter keeps a photo (not mirrored) in `Camera` in your pictures; a code (QR) held up to it is read, to open or copy. With several cameras a webcam goes before a capture card, and `camera logi` takes the one called so. It is on only while this is in the field, and only once you typed or chose something there: a link or a program that opens the launcher does not switch it on. Not on macOS; on Linux it has to be one under `/dev/video*`, which cameras that need `libcamera` are not |
| `shots`, `shots invoice` | Pictures of the screen, the newest first; by a word in their name or in the picture itself. The words are read on this machine (on Linux and macOS with `tesseract`) when you first look for one, the newest thousand pictures, and kept in gevrek's cache folder |
| `monitor` | How busy the machine is, and the programs that take the most memory |
| `uninstall tool` | Begins a program's own way to be taken off (Windows); on Linux its package manager's, Flatpak's, Snap's or Steam's, in a terminal where it asks |
| `with ~/notes.txt` | The programs that open a file, to choose one (Linux; Windows has its own list, under "Open with…" of a file) |
| `sound`, `bluetooth` | The device that is used, and those that are connected |
| `gif happy` | Moving pictures from KLIPY and GIPHY, with a key of your own for either (`gifs_key`, `giphy_key`). They move in the list, unless less is to move |
| `news panel` | What is new in gevrek (the studio lists it too, under Advanced) |
| `ext` | Extensions, see below |
| `100 usd in eur`, `weather oslo`, `define word`, `$AAPL`, `speed` | Asked of other machines, see below |
| `translate tr good morning` | Opens Google Translate |

Among the commands are "Copy words off the screen" (a part of it is chosen;
what a QR code in it says goes before the words), "Pick a colour" (not on
macOS), "Put the notifications away", "Camera" and "Confetti". Windows reads
pictures itself; on Linux and macOS `tesseract` has to be installed for the
words in them, and for codes nothing.

Names are found without their accents (`uber` finds "Über"), and Chinese ones
as they sound (`yinyue`, or `yy`, finds "音乐"). Where what is typed begins the
chosen application's name, the rest of it stands there faintly, and Tab takes
it. A picture, the beginning of a text file and a long copied text are shown
beside the list.

Many are found by name without the word, after the programs. A line that
cannot be taken back (emptying the bin, shutting down) wants Enter twice.
Ctrl+Enter on a line that copies pastes it at once into the window that was
in use. Right shows what
else can be done with a line: show a file in its folder, keep or forget a
copied text, copy several together.

What looks like a key or a token is not remembered when it is copied, nor
what a password manager marks, nor what is copied in a program `copies_not_from`
names (by its file on Windows, by its application id or the last part of that
on Linux; not on macOS). Copied texts are known after a restart too: they are kept in
gevrek's state folder, in files only you can read, on Windows encrypted with
your account. `"copies_saved": false` keeps none. Pictures are never written:
the twelve newest are known until the shell ends. On Windows and Linux a
text that is put back has the look it was copied with; Right offers it without.

**Snippets while you type.** With `"expand": true` the word of a snippet
(`;sig`) is replaced by its text in any program. Windows and Linux, and off at
first: gevrek hears every key for it. What was typed is neither kept nor
written anywhere; on Linux the compositor hears it and tells no program, and
what you type while the text comes waits for it. Nothing is put in where a password is typed, as far as the
program says that it is one: a terminal that asks for one does not.

**Keys.** `"double_tap": "ctrl"` (`alt`, `shift`) opens the launcher when that
key is pressed twice, quickly and alone. `"hyper": true` makes Caps Lock, held,
Ctrl, Alt, Shift and the Windows key together; pressed alone it is Caps Lock
still, or Escape or nothing with `"hyper_alone": "escape"` or `"nothing"`.
`hyper_key` has another key do it (`right_ctrl`, `right_alt`, `right_shift`,
`right_win`, `scroll_lock`, `insert`), and `"hyper_shift": false` leaves Shift
out of it. The first on Windows and Linux, the second on Windows: on Linux
`caps:hyper` among the keyboard's options does it. The Copilot key of newer keyboards is Win+Shift+F23, and can be
bound as that. Any line of the launcher can have a key of its own: bind it to
the command `{"command": "launcher", "typed": "window left half", "run": true}`.
It is not carried out where it could not be taken back: the launcher then opens
with it.

**Extensions.** A folder in `extensions`, in gevrek's configuration folder,
with a `gevrek.toml` (a `switchblade.toml` with `schema = 1` is read as well):

```toml
schema = 1
slug = "work"
title = "Work"

[[commands]]
name = "ticket"
title = "Open ticket"
url = "https://tickets.example.org/{arg}"
arg = "Number"

[[commands]]
name = "tidy"
title = "Tidy the downloads"
argv = ["python", "tidy.py"]
confirm = true
```

Such a command runs with your rights, as any program does: read what it starts
before you put it there. `{selection}` is what was copied last.

An extension can also bring a program of its own (WebAssembly), which answers
with lines in the launcher and with a card. That one is shut in: it reaches
only what you agree to when you install it, which can be data of its own, the
machines it names, the clipboard, and your windows. `gevrek ext install
<folder>` shows what it asks for, `gevrek ext list` what each may do, and
`gevrek ext remove <slug>` deletes it with all it kept. When its program or
what it asks for is another than you agreed to, it does not run until you
agree again. How one is made is in [PLUGINS.md](PLUGINS.md); plugins made for
Switchblade do not run.

**From elsewhere.** `gevrek launcher files report` opens the launcher with a
text in it, with `--run` its first line is carried out. `gevrek ask "20% off
150"` prints what the tools answer. `gevrek links on` has the system open
`gevrek://search?q=…`, `gevrek://tool/<word>?q=…` and `gevrek://command/<name>`
with gevrek (`off` undoes it; not on macOS). Any page can hold such an address,
so one only opens the launcher or carries out a command that is harmless.

`gevrek mcp` is a server for assistants (the Model Context Protocol, on the
standard input and output). An assistant's program is told of it so:

```json
{ "mcpServers": { "gevrek": { "command": "gevrek", "args": ["mcp"] } } }
```

It can then see your windows' titles, use the launcher and its tools (files'
names and bookmarks among them), show notifications, and read and keep
snippets. What the assistant learns goes wherever that assistant sends it. What
cannot be taken back is only shown in the launcher, for you to choose.

**What is asked of other machines.** Money (`100 usd in eur`: only the rates
are fetched, from Coinbase or open.er-api.com, not what was typed), the
weather (open-meteo.com), words (en.wiktionary.org) and shares (Yahoo) are
asked for what was typed after their word; `speed` moves up to 35 MB to and
from Cloudflare; calendars are fetched from the addresses you give; `gif` asks
KLIPY for what was typed after it, once you put a key in. With
`"online": false` none of it is asked.

The launcher learns: what is chosen for the same letters again and again
comes first for them. That is kept on this machine only, in
`launcher-learned.json` beside the counts of what was started, in gevrek's
state folder.

`desktop.shell.launcher` (the studio has it with the panels) has the rest:

```json
"launcher": {
  "answers": true,
  "links": [
    { "keyword": "mdn", "name": "MDN", "address": "https://developer.mozilla.org/search?q={query}" }
  ],
  "search_with": "mdn",
  "aliases": [{ "alias": "ff", "opens": "Firefox" }],
  "favourites": ["Firefox"],
  "hidden": ["Character Map"],
  "copies": 30,
  "copies_not": ["payroll"],
  "copies_secrets": false,
  "copies_not_from": ["keepass"],
  "copies_saved": true,
  "expand": false,
  "folders": ["D:/work"],
  "ignored": ["*.tmp"],
  "calendars": [],
  "online": true,
  "gifs_key": "",
  "giphy_key": "",
  "cards": ["event", "timer", "playing", "weather", "share"],
  "cards_weather": "Oslo",
  "cards_shares": ["AAPL"],
  "compact": false,
  "private": false,
  "double_tap": "none",
  "hyper": false
}
```

`links` takes the place of the ones there at first (`g`, `gh`, `yt`, `wiki`,
`map`). An address needs its scheme (`https://`, or a program's own such as
`obsidian://`). `search_with` is the keyword of the link on the last line;
empty, there is none, and several (`"mdn wiki"`) are offered in that order. An alias opens an installed program by its name, or one
of gevrek's commands by the name it has after a `>`. `favourites` stand first
while nothing is typed, and what is `hidden` is not listed. `copies` is how
many copied texts are remembered; one with a word of `copies_not` in it is
not. `cards` stand under the field while nothing is typed, four at the most
and each only while it has something to show: what is next in the calendars
(chosen, the meeting is joined or the agenda opens), the timer that is due
first, what plays (chosen, it stops or goes on), the weather at
`cards_weather` and the prices of `cards_shares`. `"clipboard"` adds the text
copied last, which whoever sees the launcher open can read, and `"extensions"`
what extensions have for a card. Tab goes along the
row and then the cards. The weather and the prices are asked for when the
launcher opens, at most every quarter of an hour, and only once a place or a
share is named; `"online": false` keeps them from being asked.
`compact` shows only the field until something is typed. `private` leaves
the launcher out of pictures of the screen and of what is shared of it (on
Linux a layer rule for `gevrek-launcher` does that). `folders` are looked through for files besides your home, but for what
is `ignored`.

Use `@` to browse open windows alone. For example, `@ budget` finds
windows whose title or application class contains “budget”. Type `>` by
itself to browse commands. The launcher shows eight matches at a time.
Up and Down move through the entire list. Page Up, Page Down, the mouse
wheel and the buttons beside the result count move between pages.
Right opens an application's extra actions when the arrow is visible.
Left or Escape returns to that application.

- On Linux the applications are the desktop entries, started by the window
  manager in the session's environment; after a `:` the launcher lists what
  was copied lately, to put it back on the clipboard.
- On Windows they are what the Start menu lists: the shortcuts under
  `Start Menu\Programs` of the user and of all users, and the packaged
  applications (from the Store). Uninstallers, shortcuts to a manual, a web
  page or a folder, shortcuts whose program is gone, and a second shortcut
  to the same program are left out. A program's own name finds it too
  (`winword`). What is chosen is started as the Start menu starts it: the
  shell is handed the shortcut (or the packaged application's place in
  `shell:AppsFolder`), so the program goes on when gevrek-shell stops, and
  a shortcut's "run as administrator" or working folder counts. It has the
  rights gevrek-shell runs with. Windows lets no window keep the keyboard:
  a click on another window takes it, and the launcher then closes, as a
  menu does.

**Window switcher.** Type words from the app, window title or workspace
to narrow the list. Move with Tab, Shift+Tab, the arrows or the mouse wheel.
Enter switches to the selected window. When opened with a modifier held,
releasing it picks the visible selection. With no modifier, Escape clears
the search first and closes the switcher when the field is empty.

**Control centre.** Use the shortcuts to open Workspaces, Appearance,
Panels or Key bindings in Studio. With a sound or brightness slider focused,
hold Shift and press Left or Right for a finer adjustment.

**Notification history.** Search across senders, titles and messages.
The cross on a row removes that entry from history. An active search
replaces **Clear all** with **Clear search**, keeping hidden entries safe.

**Notifications by program.** `desktop.shell.notifications.rules` says what is
done with those of one program; the first rule that is for the sender counts:

```json
"rules": [
  { "app": "Slack*", "popup": false, "sound": "never" },
  { "app": "gevrek", "history": false },
  { "app": "PagerDuty", "through": true, "sound": "always" }
]
```

`app` is the sender as the notification centre names it, or on Linux its
desktop entry; a `*` stands for any letters. `popup` and `history` (both on
unless they are switched off) are the card and the centre, `sound` is `usual`,
`always` or `never`, and with `through` it comes through do not disturb. A
question (`gevrek confirm`) is shown whatever a rule says. On Windows this is
for what gevrek itself shows: other programs' notifications are Windows' own.

**Why a window is not to be seen.** `gevrek why firefox` (or a window's number)
says it: its workspace is not the one in view, it is minimized, it lies under
another window or beside every display, it is a scratchpad that is put away;
and which rules are for it.

**What a program is doing.** `gevrek status working "Compiling" --progress
37` says so, from any terminal or script; the states are `working`,
`waiting`, `done` and `error`, and `gevrek status clear` takes it away. It
belongs to the window it was said in, and goes with it. `waiting` has the
window ask for attention, as a program does that wants you to look: its
button on the panel and its workspace show it. `done` and `error` are there
until you come back to the window. `gevrek state` lists what is said, and
`gevrek log --json` tells of each change (`status.changed`). Several at once
in one window need a name each (`--id tests`). Where a program has all of its
windows in one process, as Windows Terminal does, and another of them has the
keyboard, say which it is with `--window` and the id `gevrek state --json`
lists. (`gevrek status` alone still says which parts of gevrek run.)

**A question.** `gevrek confirm "Deploy?" && ./deploy.sh` asks on a card where
the notifications are, and waits for the answer. The exit code says it: 0 is
yes, 1 is no, 2 that it could not be asked (gevrek or its shell does not
run), 3 that nobody answered within `--timeout` seconds; so `&&` goes on
after a yes alone. `--yes "Ship it"` and `--no "Not now"` name the buttons,
and a second text is written below the question. The card takes no key by
itself, so nothing you type answers it: Super+Shift+N (`next_waiting`, below)
opens the question that waits the longest in a box with the keyboard, where
the arrows and Enter answer it and Escape leaves it for later. The card stays until one of
its buttons is pressed, also while you are not to be disturbed, and goes when
the command that asked does (Ctrl+C). Asked while the screen is locked, it is
there once it is not. (Not `gevrek ask`: that is what the launcher's tools
answer, and it ends well whatever they find.)

The panel's module `programs` (add it in the studio's "Panels") shows the
one of them that wants you most and how many more there are, and nothing
while there are none; a press lists them, and a press on a line goes there.
The panes of the terminal beacon are among them by themselves, from version
1.0.9 on and where its sessions are kept (`[session] persist`): a command
that has run for three seconds, and whatever asks for attention. A session
no window shows is opened. In a shell of beacon's, `gevrek status` is of its
pane.

`gevrek shell next_waiting` (Super+Shift+N; a configuration of an earlier
version has no key for it: add the shell's action "To what waits for you,
and back" in the studio) goes to what waits, on whatever workspace: a
question of `gevrek confirm` before all else, then first
the programs that say so and beacon's panes, then the windows that ask for
attention. The same again goes to the next, each once, and after the last
back to the window you came from. Going elsewhere yourself ends the round.

**Dictation.** A key bound to the shell's action "Dictate" (`dictate`, or
`gevrek shell dictate` by command) listens to the microphone; the same key
again ends that, and what was said is typed into the window in use, as one
line. No key has it until you give it one. What hears is a program on your
machine, and nothing is sent anywhere unless that program sends it: the
recording is a file only you can read, deleted once the program has read it.

1. Install [whisper.cpp](https://github.com/ggml-org/whisper.cpp), so that
   `whisper-cli` is on the `PATH`, and one of its models (`ggml-base.bin` is
   a good first one; those with `.en` know English only).
2. In the studio, "Shell", "Dictation": the model's file, and the language
   you speak, or `auto`.

With `live` on, what was heard until then is shown while you speak. The
program is started again and again for that, which is work for the machine, so
it is off until you want it; a program that asks a service on the internet
would ask it each time.

Any other program does as well: `command` in the same place is its command
line, with `{file}` for the recording, and it has to write the words and
nothing else. Where they cannot be typed they are put on the clipboard. A recording ends by itself after five minutes. macOS
has dictation of its own, and Windows a second one under Win+H where no
binding of gevrek's has that key.

**Notifications on Windows** are gevrek's own: what gevrek itself has to
tell. gevrek does not take the place of the system's notification centre;
what other programs send stays there. Two things arrive:

- what the window manager has to tell (its notices, such as another program
  on the same keys), once when it arises; its yellow mark stays on the panel
  for as long as it holds;
- what a command sends: `gevrek notify "Backup done" "Three files were
  copied."` (the text may be left out). Useful at the end of a script.

A notification is a card at the top right of the display with the keyboard,
under the panel. It never takes the keyboard, goes by itself after six
seconds (a notice after twelve), and at once on a click. The `notifications`
module of the panel is a bell: it opens what arrived, the newest first, with
a button that forgets all of it and the switch for "do not disturb" (kept,
not shown); Escape or a click elsewhere puts the list away. `gevrek shell
notification_center` and `gevrek shell do_not_disturb` do the same from a
key. Where the cards are and how many are shown is not a setting yet (top
right, five), and what arrived is forgotten when the shell stops.

**The on-screen display on Windows** is a small surface near the bottom of
the display that shows a value for a moment. It shows how loud the sound is
whenever that changes, whoever changed it: the volume keys are the system's
on Windows, and Windows shows its own display for them as well; with
`"osd": {"volume": false}` in `desktop.shell` gevrek leaves it to that one.
A key bound to `volume_up`, `volume_down`, `volume_mute` or `mic_mute`
changes the default device itself, by five in a hundred. `gevrek shell osd
"Backup" 40` shows words with a level from 0 to 100, `gevrek shell osd
"Done"` words alone. The layout and the workspace are not shown on a change
yet (nor are they on Linux); brightness and the media keys are not there on
Windows.

**The power menu on Windows** (`gevrek shell power_menu`, or the `power`
module of the panel): lock, sign out, sleep, restart, shut down, in the
middle of the display, with the keyboard (L, O, S, R, P; Escape closes).
They are the system's own calls, so signing out ends the Windows session,
not only gevrek. Sign out, restart and shut down need a second, separate
press. Holding the key does not confirm.
Programs with unsaved work are asked first, as when the Start menu is used.
`gevrek shell lock` locks at once.

**Locking, the displays and the idle times.** `gevrek lock` locks the
screen and `gevrek displays-off` switches the displays off until the next
key or movement, on both systems; they are the shell actions `lock` and
`displays_off` (Super+Alt+L and Super+Shift+P) by names of their own, and
like those need `gevrek-shell` running on Windows. On Linux gevrek is the
session: its own lock screen locks, and the screen locks and the displays
switch off by themselves after `desktop.session.lock_after_minutes` and
`displays_off_after_minutes`. A machine on its battery sleeps by itself
after `sleep_after_minutes_on_battery` (0, as it is at first: never); on
the mains it stays awake, and once unplugged the whole time is counted
from then. A program that keeps the screen awake, or a window that fills
the display, holds all three off. On Windows all of it is the system's: the
lock is Windows' lock screen, the displays are switched off by Windows'
own command for it (a moment after it is asked for, so that letting the
keys go does not switch them on again), and when the screen goes dark and
the machine sleeps by itself is decided by the power plan in use
(Settings, System, Power), which gevrek reads and never changes. `gevrek
health` reports those times, marked as the system's ("Displays off: after
10 minutes on mains, after 3 minutes on battery", "Sleep: never", and
whether a password is asked for on waking where Windows says), and the
Session page of the settings program shows them above the two settings. A
configuration that sets `lock_after_minutes`,
`displays_off_after_minutes` or `sleep_after_minutes_on_battery` is not
kept on Windows, and the window manager says so in a notice (`gevrek
health`, the panel's mark, a notification of the shell) instead of letting
it be believed. With
`GEVREK_POWER_DRY_RUN` set in the shell's environment nothing of this, nor
anything the power menu offers, is carried out: it is logged as what it
would have been (the desktop checks run so).

**The list of shortcuts on Windows** (`Win+F1`, `gevrek shortcuts`) is a
surface of the shell where the shell runs: no window to tile or to keep
floating. Typing searches it; "super" and "win" both find the chords with
the Win key. Without the shell, the same key opens the settings program's
window with the same list, as before.

Super+T starts a terminal (Windows Terminal on Windows, kitty elsewhere). Any
other program can be put on a key with the binding command "Start a program"
(`{"command": "exec", "program": "firefox", "args": ["--new-window"]}`), or
started from the command line with `gevrek exec firefox --new-window`.

**The editor's graph.** A wire is made by dragging from one pin to another
(or by clicking one and then the other). "Tidy" puts the nodes in order, from
left to right the way things happen; "Fit" shows the whole graph. A node
shows what it is set to in its header (the keys of a key node, the text of a
text node).

**What can start it.** Besides windows, keys and the start, nodes of the
graph wait for something outside the windows:

| Node | Runs when | Its pins say |
| --- | --- | --- |
| On File Changed | A file is another than it was, or a folder has other files in it (`~/notes.txt`). Looked at every second, and told of once it is whole | its path |
| On Command Finished | A command in Beacon that ran for three seconds or more is over, or a program said `gevrek status done` (or `error`). `only_failed`: only where it failed | what ran, its session, whether it failed |
| On Battery Low | The battery, in use, is down to so many percent | how full it is |
| On Notification | A notification arrived: of a program, with these words in it, or any. On Windows these are gevrek's own (`gevrek notify`): the system keeps the others to itself | its program, title and text |
| On Program Waiting | A program said that it waits for you (`gevrek status waiting`), or one in Beacon does | what it says, its session |

The same notification, or the same program, starts a node once a second at
the most, so that a node that notifies does not start itself for ever. These
need the shell to run (it does, unless you switched it off); a script can
tell the graph as well:
`gevrek dispatch '{"command":"happened","what":{"kind":"file_changed","path":"/tmp/x"}}'`.

## Workflows

A workflow is a workspace to come back to: its programs with what they were
started with and the folders they were in, its layout and the order of its
windows, which of them share a tile as tabs, where the floating ones stood, and under the layout Space the places
on the canvas.

```
gevrek workflow save site      # the workspace in use, under a name
gevrek workflow open site      # a workspace of that name, with all of it
gevrek workflow list
gevrek workflow remove site
```

The launcher has the same: `workflow save site`, and `workflow site`. For a
key, bind the command "Start a program" to `gevrek workflow open site`.

- Opened while its workspace has windows, it is only shown.
- A window of the terminal Beacon is kept with its session, whose shells run
  on or are brought back by Beacon. A session that a window shows elsewhere
  stays there.
- Each window is waited for a minute, and known by its process or its
  program's name. What is in a program (its tabs, its documents) is the
  program's own to bring back.
- Left out, and said so when it is saved: folders of Windows' Explorer, older
  Store apps, and programs that run as an administrator.

Each is a file, `workflows/site.json` in gevrek's configuration folder, to be
changed by hand as well. A program's arguments are written there as they
were: look at them before you share such a file.

## Zones on the desktop

- **Zones** are boxes on the desktop that hold its *icons*: zones filled
  by hand, portals that show a folder, smart zones that fill themselves,
  rules that sort, saved layouts, one arrangement for each set of
  displays. They are `desktop.zones` (off until `enabled` is set), drawn
  by the shell, and driven from the command line with `gevrek zones`:

  ```sh
  gevrek zones list
  gevrek zones create --title Work
  gevrek zones add work report.pdf
  gevrek zones rules dry-run
  gevrek zones events --json
  ```

  **Super+Z** brings them above the windows, and again puts them back;
  **Super+Shift+Z** hides and shows them. On Windows, Explorer's own desktop icons are put
  away while zones are shown and come back when they are switched off;
  `gevrek zones restore-explorer` brings them back at any time.

Everything about them (each feature by pointer, key, configuration and
command line, the rules, the events for status bars, what happens to
Explorer's icons) is in [zones/user-guide.md](zones/user-guide.md).

## Touchpad gestures

Gestures work with a Precision Touchpad on Windows and with any touchpad
libinput reports on Linux. Gesture settings live under `desktop.gestures`. This fragment maps a
three-finger swipe left to the next workspace:

```json
{
  "schema_version": 22,
  "gestures": {
    "enabled": true,
    "idle_timeout_ms": 350,
    "axis_lock_ratio": 1.25,
    "profiles": [
      {
        "name": "Next workspace",
        "enabled": true,
        "fingers": 3,
        "direction": "left",
        "distance_percent": 18.0,
        "command": {
          "command": "switch_workspace_selector",
          "selector": { "kind": "next" }
        }
      }
    ]
  }
}
```

The editor is the easiest way to add gestures because its action picker builds
the typed command object and validates ambiguous finger/direction pairs before
Apply. Hardware and recognition state are also available from `gevrek state`
and the expanded overlay.

## Default applications

The studio's page **Default applications** (under Session) says which
program opens web addresses, mail, folders, text, PDF files, pictures,
music, video and archives, and below them every other kind of file or
address there is a choice for, to be searched by name, type or ending. A
kind that is not listed can be typed and added.

These are the system's own defaults, not gevrek's configuration, so every
program follows them:

- **Linux**: the program picked is written into `~/.config/mimeapps.list`
  at once (the MIME Applications specification: `xdg-open`, GLib and the
  portals, KDE read it). A default for the same kind in
  `~/.config/gevrek-mimeapps.list`, which would be read first, is taken
  out. The arrow beside a kind the person chose takes the choice back:
  the system's default holds again.
- **Windows**: no program may set another's default (Windows keeps the
  choice with a hash only it makes). **Change…** opens Windows' own
  chooser for one ending, and the default apps of the Settings for an
  address or a role; **Read again** shows what was chosen there.
- **macOS**: LaunchServices sets it; macOS asks to confirm a new web
  browser. macOS keeps no list of every type, so the page lists the common
  ones, and any other is typed (`public.html`, `https`).

## The pointer

`desktop.cursor` chooses the pictures of the pointer, the same on every
system; in the studio they are on the Appearance page, under **Pointer**:

```json
{ "cursor": { "set": "molasses", "size": 0 } }
```

| `set` | |
|---|---|
| `molasses` | Dark with a light line around it. The one a new gevrek has. |
| `sesame` | Light with a dark line around it. |
| `ember` | An arrow without a tail, in the colour of the crust. |
| `pixel` | Drawn in large square pixels. |
| `beacon` | Larger, yellow between black and white lines: easy to find. |
| `system` | None of gevrek's: the pointer the system has. |

`size` is in logical pixels, from 16 to 96; 0 is the usual size, 24. The
pictures are drawings, so they are sharp at every size and scale.

- **Linux**: the set is written as a cursor theme (`gevrek-molasses` and so
  on) into `~/.local/share/icons`, and the programs gevrek starts are told of
  it (`XCURSOR_THEME`). gevrek's own pointer changes at once; a program that
  draws the pointer itself takes it as it next starts. GTK 3 programs go by
  GNOME's setting instead (`org.gnome.desktop.interface cursor-theme`), which
  gevrek leaves alone. A theme named in `platform.wayland.cursor_theme`, or
  as `XCURSOR_THEME` in the session's variables, counts for more than the set.
- **Windows**: the set stands in for the system's pointers while gevrek
  runs. Your own scheme is not changed, and is back when gevrek stops.
- **macOS**: as on Windows, by calls of the window server that Apple does
  not document. Where a macOS refuses them the pointer stays the system's,
  and the log says so.

## An accent of your own

`desktop.appearance.theme.accent` is one of the palette's colours (`base0D`),
`wallpaper`, or any colour as `#rrggbb`, with or without a palette. The
studio has it on the Appearance page, under **Theme**: **A colour of your
own** shows a few to start from and a field for every other. The borders, the
panel and the other surfaces take it, and with a palette so do the programs
the theme's colours are given to.

## Settings for one system only

What only one backend can apply lives under `desktop.platform`, so one
configuration file works on every system:

```json
{
  "platform": {
    "windows": { "backdrop": "Mica", "corners": "Round", "shadow": "default" },
    "wayland": { "xwayland": true, "cursor_theme": "", "cursor_size": 0 }
  }
}
```

`platform.windows` holds what the Windows compositor does for windows
(backdrop, corner rounding, frame shadow); `platform.wayland` whether X11
programs run through Xwayland and the cursor theme programs are told to use.
Each backend ignores the other's section. Files written before schema version
21 had the three Windows settings under `desktop.appearance`; they are read
as they are and written in the new layout the next time they are saved.

A window rule can match the **Application id**: what a Wayland program calls
itself (`org.mozilla.firefox`), and on Windows the program name without
`.exe` (`firefox`), so a rule on it can serve both systems.

Window rules can opt floating applications into **Persistent size**. gevrek
then remembers their last positive floating dimensions by executable and
initial class/title, restores the dimensions on the next launch, and preserves
the cache across graceful WM restarts. The Dynamic Geometry & Decorations
starter demonstrates this together with matching, floating, centering, and
native decoration effects. **Minimum size** and **Maximum size** can use pixels
or percentages of the monitor work area and are enforced while a floating
window is resized. **Keep aspect ratio** follows the user's dominant resize
axis while honoring those bounds.

**Hide from capture** keeps a window out of every picture other programs take
of the screen on Linux: screenshots, recordings and sharing show what is behind
it, and it cannot be shared by itself. You see it as before.

```json
{ "name": "Passwords", "effects": [ { "HideFromCapture": true } ],
  "predicates": [ { "kind": "AppId", "strategy": "Equals", "value": "org.keepassxc.KeePassXC" } ] }
```

Its title is still on the panel and on a strip of tabs, which are in the
picture. On Windows and macOS a program can only do this for its own windows,
and the effect does nothing there. The match **IsShared** (Linux too) is for a
window that is shared or recorded by itself just now: a border of another
colour, say, for as long as somebody is looking on.

The same rule editor exposes three distinct focus policies: **No initial
focus** prevents launch-time focus stealing, **Never focus** rejects every
focus attempt, and **Ignore follow-mouse** exempts a window only from
focus-follows-mouse. **Stay focused** takes precedence when a rule explicitly
combines contradictory policies.

The CLI can push either a complete `Config` JSON file or a raw `NodeGraph`:

```powershell
target\release\gevrek.exe push config.json
```

Manual Trigger nodes can be fired from the editor. Common runtime actions are
also available directly:

```powershell
target\release\gevrek.exe focus-next
target\release\gevrek.exe focus-previous
target\release\gevrek.exe focus-last
target\release\gevrek.exe focus-window "title:Visual Studio Code"
target\release\gevrek.exe focus-window tag:communication
target\release\gevrek.exe focus-window "class:re:^(Chrome_WidgetWin|MozillaWindowClass)"
target\release\gevrek.exe focus-window "initialtitle:re:^Project .* - Editor$"
target\release\gevrek.exe move-window tag:scratch 40 0 --relative
target\release\gevrek.exe resize-window tag:scratch 80 40 --relative
target\release\gevrek.exe pin-window tag:overlay
target\release\gevrek.exe toggle-fullscreen-window pid:4242
target\release\gevrek.exe toggle-pseudotile-window class:WindowsTerminal
target\release\gevrek.exe tag-add-window class:Dialog urgent
target\release\gevrek.exe tag-clear-window tag:temporary
target\release\gevrek.exe move-window-to tag:communication name:chat
target\release\gevrek.exe close-window title:Temporary
target\release\gevrek.exe move-to-next
target\release\gevrek.exe workspace 0
target\release\gevrek.exe workspace name:code
target\release\gevrek.exe workspace back
target\release\gevrek.exe move-to +1
target\release\gevrek.exe group-toggle
target\release\gevrek.exe group-next
target\release\gevrek.exe group-toggle-window tag:communication
target\release\gevrek.exe group-next-window tag:communication
target\release\gevrek.exe group-focus-window class:Browser 2
target\release\gevrek.exe group-lock-window tag:communication
target\release\gevrek.exe group-move-window-forward pid:4242
target\release\gevrek.exe layout-set dwindle
target\release\gevrek.exe layout-set floating
target\release\gevrek.exe layout-set scrolling
target\release\gevrek.exe layout-set space
target\release\gevrek.exe layout-ratio 0.55
target\release\gevrek.exe layout-promote
target\release\gevrek.exe dwindle-direction horizontal
target\release\gevrek.exe dwindle-cycle-split
target\release\gevrek.exe scratchpad terminal
target\release\gevrek.exe shortcuts
target\release\gevrek.exe submap resize
target\release\gevrek.exe submap-reset
target\release\gevrek.exe dwindle-preserve-split
target\release\gevrek.exe dwindle-pseudotile
target\release\gevrek.exe toggle-float
target\release\gevrek.exe tag-add communication
target\release\gevrek.exe tag-toggle urgent
target\release\gevrek.exe rule-disable "Float picture-in-picture"
target\release\gevrek.exe rule-toggle "Float picture-in-picture"
target\release\gevrek.exe capabilities
target\release\gevrek.exe config-pull live-config.json
target\release\gevrek.exe config-validate live-config.json
target\release\gevrek.exe rule-list
target\release\gevrek.exe rule-upsert browser-rule.json
target\release\gevrek.exe rule-remove "Browser"
target\release\gevrek.exe log --json
```

**A setting for now.** `gevrek set focus.history_size 50` changes one setting
of what runs and leaves the file as it is: it is over with the next start, or
when the file is read again. Without a value it prints what the setting is;
`--save` writes it into the file at once. `gevrek unsaved` lists what runs
without being in the file, `gevrek unsaved save` writes it there and `gevrek
unsaved drop` goes back to the file. What the studio saves is all that runs,
with what you were trying. `gevrek schema --settings` lists the places.

Several typed actions can run as one uninterrupted WM batch. The file uses
the same tagged command objects as bindings:

```json
[
  { "command": "switch_workspace_selector", "selector": { "kind": "name", "value": "code" } },
  { "command": "set_layout", "layout": "Dwindle" },
  { "command": "set_layout_ratio", "ratio": 0.58 }
]
```

```powershell
target\release\gevrek.exe batch workspace-setup.json --stop-on-error
```

## External extensions

External tools can discover the versioned `extension_events_v1` capability,
then subscribe directly over gRPC or consume newline-delimited JSON from:

```powershell
target\release\gevrek.exe log --json
```

Each line is a complete event object suitable for scripts and long-running
satellite tools:

```json
{"event":"window.moved","fields":{"height":"900","width":"1440","x":"120","y":"80"},"timestamp_ms":42,"window_handle":99}
```

The stable event vocabulary covers runtime lifecycle, configuration reloads,
binding triggers, dispatch success or failure, and window lifecycle, focus,
movement, sizing, dragging, minimization, restoration, and metadata changes.
Extensions can respond through the same typed CLI, `Dispatch`, or
prevalidated `DispatchBatch` command surface used by the editor.

## This desktop from another machine

gevrek can show this desktop to a VNC viewer on another machine and take its
keyboard and mouse: gevrek studio, page "Remote desktop". It is off until you
switch it on and set a password. [REMOTE.md](REMOTE.md) has the rest.

## Installing a build

```sh
cargo xtask install            # release build to ~/.local/bin
cargo xtask install --prefix /usr/local
```

A session runs the installed programs, never the build in `target/` that is
being worked on. The build installed before is kept in
`<prefix>/lib/gevrek/previous`.

## Releases and updates

```sh
cargo xtask dist               # what a release offers, under target/dist
```

On Windows that is `gevrek-windows-x64.zip` (the programs with
`install.ps1`) and, where Inno Setup 6 is installed, the setup program
`gevrek-windows-x64-setup.exe`. On Linux it is `gevrek-linux-x64.tar.gz`,
and the `.deb` and the `.rpm` where dpkg and rpmbuild are there.
`cargo xtask dist deb` makes the named ones only, and fails if it cannot.

A release is made by GitHub (`.github/workflows/release.yml`) when a tag
`v<version>` is pushed, where `<version>` is the one in `Cargo.toml`: it
builds these files on Windows, Ubuntu and Fedora, tries each package, and
publishes them with `SHA256SUMS.txt`.

A gevrek that was installed on Windows from the zip or the setup program
updates itself from those releases (`crates/update`):

```powershell
gevrek update                  # get the newest release and install it now
gevrek update --check          # only say whether there is one
gevrek update --automatic off  # do not look by itself (on: look again)
```

Unless turned off, `gevrek start` leaves a look for a newer release running
behind itself, at most once a day. It asks GitHub for the latest release
(with nothing but `gevrek/<version>` as its User-Agent), downloads the zip
of a newer one, checks it against the release's `SHA256SUMS.txt`, and
unpacks it in the state folder. Nothing that runs is touched. The next
`gevrek start` that finds nothing of gevrek running puts the new programs in
place first, moves the old ones to the folder `previous` beside them, and
starts the new build; a notification says so. If a step fails, the old
programs are put back and gevrek starts as it was.

A build made from the sources (`cargo xtask install`) is not replaced:
there `gevrek update` only says what the newest release is. The same on
Linux, where the package manager updates.
