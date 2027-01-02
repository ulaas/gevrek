# What is new in gevrek

For each thing a person can see or do: what it is, and a sentence or two. The studio shows this list
("What is new", under Advanced) and the launcher finds in it (`news`).

## Not released yet

- **A Space that stays zoomed out.** With `desktop.layouts.space.stays_far` a
  Space looks as it does in Super+O until you use a window: a press on one goes
  to it at full size, and Super+O or a press on the empty desktop goes back. On
  Windows, for one display at a time; it is off unless you switch it on.
- **No window stays unseen.** A window whose picture was shown in the overview
  while gevrek was killed on Windows is seen again when gevrek is started.
- **A password where there is a fingerprint reader.** The dialog that asks for
  your word for the system gave an empty password once the reader had given up,
  and took none after it. A password works there now, before, during and after the
  wait for a finger, and a check that ended can be tried again.
- **Login and lock do not wait for a finger first.** A password you type is
  checked at once, also where the system's own logins ask the reader before it.
- **Dialogs are as tall as what they say.** Those that ask for a password, for
  control of the desktop or for an answer were cut at the bottom by a long text.
- **The password dialog comes after an update of polkit too.** It was not shown
  again until the next login.

## 0.9.1 (2027-01-01)

- **A panel stays above the windows.** Going to the overview of a Space and
  back could leave the panel below them: Windows took the pictures the windows
  move as for a program that fills the display.
- **A window of a Space stays cut after the overview.** One that had been out of
  view could be seen on the display beside once it came back.
- **Round corners at the edge of a display.** A window that is cut at its
  display's edge on Windows keeps its round corners where it is seen. They were
  square, and stood out past its border.

## 0.9.0 (2027-01-01)

- **Space.** A layout that is a canvas larger than the display: windows lie
  where you put them, their edges meet, and Super+O zooms out to where they
  really are. Windows that float can be moved there too.
- **A map of a Space.** While something is out of view, a corner of the display
  shows the whole canvas, small; a press on a window there goes to it.
  `desktop.shell.space_map` moves it or switches it off.
- **Workflows.** A workspace is saved under a name, with its programs and
  where their windows stand, and opened again. Windows that were tabs of one
  group are tabs again.
- **What programs are doing.** A program can say that it works or waits; its
  window and a module of the panel show it, and a key goes to what waits for
  you. `gevrek confirm` puts a question on a card, and that key answers it by
  the keyboard.
- **Beacon.** The launcher lists its sessions, opens one again and gives a
  pane a window of its own.
- **A remote desktop.** Use this machine from another one, or have windows of
  another machine among your own. Two machines come to know each other by a
  short code, and send each other files and notifications.
- **Remote windows after a change of workspace.** On Windows, a window of
  another machine is no longer white when its workspace is shown again.
- **Sizes of the pointer.** The studio has one more between small and usual, and
  none above 48 pixels any more.
- **More that automations start with.** What happens outside the windows,
  such as a display that is connected or a time of the day.
- **Dictation.** What is said is typed into the window in use, by a speech
  program on this machine. With `live`, the words are shown while you speak.
- **A launcher with tools.** Emoji, snippets, files, scripts, timers, sums,
  money, the weather, notes, bookmarks and more, each found by its word; `/`
  lists them.
- **Pictures of the screen by the words in them.** `shots invoice` finds the
  one that says so.
- **Emoji put together.** `emoji add dog, fire = This is fine` keeps up to six
  under a name.
- **Snippets of other programs.** Those of Raycast, Alfred, TextExpander,
  Espanso and macOS are taken in by `snip import`, and Raycast's quicklinks
  with them.
- **Extensions with programs of their own.** They answer in the launcher's list
  and on a card, and reach only what you agreed to when you installed them.
  `gevrek ext install` asks; `ext list` and `ext remove` do the rest.
- **Windows at the edge of a display.** Under Scrolling and Space on Windows, a
  window that reaches past its display's edge is cut there instead of hidden,
  its border, its glow and the outline Windows draws with it, and is whole in
  the overview.
  `cut_columns_at_displays` switches it off.
- **Files out of the launcher.** A file it found can be dragged into another
  window.
- **Programs hidden and shown again.** `hide` and `show` minimize the windows
  of a program and bring them back.
- **Rules for notifications.** For each program you can say whether its
  notifications are shown, kept and heard, and whether they come through do
  not disturb.
- **A panel for empty workspaces.** A panel with `hide` set to `occupied` goes
  once its workspace has a window.
- **Why a window is not to be seen.** `gevrek why firefox` says whether it is on
  another workspace, minimized, under another window or changed by a rule.
- **Windows kept out of screenshots on Linux.** The rule effect
  `HideFromCapture` leaves a window out of every picture and recording of the
  screen; `IsShared` matches a window that is being shared.
- **A font's weight, or its file, for a panel.** `font` of a panel or a module
  takes `Inter SemiBold` or the path of a font file.
- **Something else in a screen share on Linux.** While a program is shown a
  window or a display, you can change which one, and it need not ask again.
- **Virtual displays on Linux.** `gevrek virtual-display add` makes a display
  that is only in memory, for the windows others may see.
- **Programs in a sandbox on Linux.** A Flatpak is no longer offered pictures of
  the screen, made-up keys or the windows of others; it asks through the portal.
- **The remote desktop on Windows no longer ends by itself.** It could when two
  of its threads looked at the clipboard at once.
- **Side by side, once.** `gevrek tile-once` arranges the floating windows and
  leaves them floating.
- **A setting for now.** `gevrek set focus.history_size 50` changes what runs
  and not the file. `gevrek unsaved` lists, saves or drops such changes.
- **A mistake in the configuration file is shown.** The panel says what is wrong
  with it while what was read last goes on running.
- **The camera in the launcher.** `camera` shows your camera's picture on
  Windows and Linux, takes a photo and reads a QR code held up to it.
- **Cards in the launcher.** Under the empty field stand the next event, the
  timer that is due first and what plays. The weather of a place, the prices
  of shares and the text copied last can be added in the settings.
- **What is in a menu on Windows.** In `menu`, a menu that a program draws
  itself can be chosen to list what is in it.
- **Snippets while you type on Linux.** With `expand` on, a snippet's word
  becomes its text in any program; and a key pressed twice opens the launcher
  (`double_tap`).
- **Menus and tabs on Linux.** `menu save` presses a menu's item in the window
  in use, and `tabs mail` goes to a tab of any window.
- **Emoji in colour.** The launcher draws every emoji the way your system
  does, the newer ones too.
- **Programs taken off on Linux.** `uninstall` finds what brought a program,
  and `with notes.txt` opens a file with a program you choose.
- **Copied texts on Linux.** They are put back with the look they were copied
  with, and programs can be named whose texts are not remembered.
- **Smoother motion.** What moves is drawn at the display's own rate, on every
  system.
- **No flicker on Windows.** A window that comes in is seen once, and only
  gevrek moves the windows it manages.
- **A login that looks like your desktop on Linux.** Beside the wallpaper and
  keyboard of whoever logged in last, gevrek's own login takes their theme,
  fonts, pointer and the scale of their displays.
- **Icons are there at once.** The launcher, the window switcher and the panel
  open with their programs' icons instead of showing letters first.
- **How do I?** After a `?` the launcher finds your own keys and the lessons
  for what you want to do: `? move a window`.
- **Lessons by name.** `gevrek tutorial list` names them and `gevrek tutorial
  tabs` takes one; the studio lists them too. The lessons on scratchpads and on
  the settings are now done, and not only read.
- **Your keys on one page.** To read or to print, at the tour's end, from the
  studio, or with `gevrek shell keys_page`.
- **Less work with several displays on Linux.** A program that draws on one
  display no longer has the other displays' pictures put together again.
- **Safer against broken programs on Linux.** A made-up keyboard whose layout is
  not as long as it says is refused; it could end the whole session.
- **Quieter at rest.** A desktop nobody touches is left alone by gevrek too:
  the shell asks Windows for what plays and no longer for every sound device,
  and on Linux the window manager sleeps until something is due. What both
  cost is written into their logs every five minutes.
- **Tab in the launcher.** Two machines whose names begin with nearly the same
  letter no longer end the shell.
- **A log that says what matters.** A fault names its window and what was
  asked, a key at the edge of the desktop is no error any more, and the warning
  that Windows took gevrek's keys away comes only where somebody is typing.
- **What is owed to others.** What comes from Switchblade and from ratspace, as
  data, as code or as an idea, is said in `THIRD-PARTY-NOTICES.md`, which every
  package now brings along.
- **macOS, steadier.** News of a window that has closed is no longer read from
  memory that was let go, and the window manager and the shell let go of what
  macOS lends them at each turn. Not yet tried on a Mac.

## 0.8.7 (2026-12-30)

- **The launcher answers.** Sums, measures and times are worked out as you
  type, the web is searched, and what you choose often comes first.
- **Programs that freeze.** On Windows they no longer take gevrek along.
- **Lighter borders and glows on Windows.** They are composed, not painted, and
  a window laid out at another size goes there as a picture.
- **Sleep on battery.** The machine sleeps by itself, if you want it so.
- **Closing from the taskbar.** A window's menu there closes the window.

## 0.8.6 (2026-12-26)

- **Borders on Windows.** A window that closes takes its border along.

## 0.8.5 (2026-12-26)

- **Log in and unlock by a finger.** On Linux, where there is a reader.
- **Pointers.** Five sets of gevrek's own on every system, in an accent of any
  colour and a small size.
- **Fonts in the panel.** Each module has a font and a size of its own, and the
  panel keeps beside the notch of Apple's laptops.
- **When the screen locks.** It has a card of its own in the studio.
- **Night light on more displays.** On Linux it works where a display has no
  gamma ramp.

## 0.8.4 (2026-12-21)

- **Several displays.** What is asked for on a panel opens on that panel's
  display.
