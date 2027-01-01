# The tutorial, lesson by lesson

This page is made from the lessons themselves (`crates/tutorial/src/lessons.rs`)
and held against them by a test: change a lesson, then
`GEVREK_BLESS=1 cargo test -p gevrek-tutorial written_out`.

`gevrek tutorial` begins the tutorial, or goes on where it was left. It runs
on practice windows, on a workspace of its own, and says each step with the
keys of *your* configuration; the keys below are the ones gevrek starts with,
where Super is the key your shortcuts are held with (the Windows key). A step without keys is
done with the button on the tutorial's card.

## The tour

What everybody needs, offered at the first start: one lesson after the other.

### Windows arrange themselves (`tiling`, about 2 min)

Know what gevrek does with windows, and why nothing overlaps.

1. These are practice windows, on a workspace of the tutorial's own.
   Your own windows are where you left them, and stay there.
2. They float, as on any desktop: you would place each one by hand. Let gevrek place them.
   Every window gets a share of the display. None lies over another.
3. Close the window that has the keyboard. (`Super+Q`)
   The others take its room at once: there is never a hole to fill.
4. Open another window.
   It gets a place, and the others make room for it.
5. The coloured border is around the window that has the keyboard.
   What you type goes there. The next lesson moves it.

### Going from window to window (`focus`, about 1 min)

Give any window the keyboard without reaching for the pointer.

1. Go to the window on the right. (`Super+RIGHT` or `Super+L`)
   The border goes with the keyboard.
2. Now to the one below. (`Super+DOWN` or `Super+J`)
   Left, right, up and down: the window that lies that way.
3. And back to the left. (`Super+LEFT` or `Super+H`)
   A press with the pointer on a window does the same. The keys are quicker once the hands know them.

### Moving a window (`move`, about 1 min)

Put a window where you want it among the others.

1. Move this window to the right. (`Super+Ctrl+RIGHT` or `Super+Ctrl+L`)
   It changes places with the window that was there.
2. And back to the left. (`Super+Ctrl+LEFT` or `Super+Ctrl+H`)
   The keys to move are the keys to go, with one more held.

### Workspaces (`workspaces`, about 2 min)

Keep things apart on workspaces, and take a window along.

1. Show the next workspace. (`Super+PAGEDOWN` or `Super+U`)
   A workspace is a desktop of its own. This one is empty; the practice windows wait on the one before.
2. Go back to the one before. (`Super+PAGEUP` or `Super+I`)
   The panel shows the workspaces of this display; a press on one shows it.
3. Take the window that has the keyboard to the next workspace. (`Super+Ctrl+PAGEDOWN` or `Super+Ctrl+U`)
   The window goes, and the view goes with it.
4. Bring it back. (`Super+Ctrl+PAGEUP` or `Super+Ctrl+I`)
   Workspaces with a number have keys of their own: the number to show one, and one more key held to take a window there.
5. Look at every window of this workspace at once. (`Super+O`)
   A press on a window there gives it the keyboard. The same key, or Escape, puts the overview away.

### Starting programs (`launcher`, about 1 min)

Start any program with a few letters.

1. Open the launcher. (`Super+D` or `Super+SPACE`)
   It lists the programs of this machine, the ones you start most first.
2. Type a few letters of a program's name; Enter starts the one that is marked.
   After a > it finds everything gevrek itself can do, after a : what you copied lately. Tab goes to the row of buttons under the field.
3. Put it away with Escape.
   Nothing is started.

### Giving a window more room (`shape`, about 2 min)

Make a window wider, give it the whole display, or lift it off the others.

1. Make this window wider. (`Super+EQUALS`)
   Its neighbour gives the room: the windows still fill the display.
2. Give it all the room. (`Super+F`)
   The other windows are behind it, where they were.
3. And back among the others. (`Super+F`)
   The same key again.
4. Let this window float. (`Super+V`)
   A floating window lies over the others and keeps the size you give it: for a dialog, a calculator, a film in a corner.
5. Put it back among the tiled ones. (`Super+V`)
   The same key again.

### The settings: gevrek studio (`studio`, about 2 min)

Know where everything is changed, and how to open it: it does not open by itself.

1. Everything about gevrek is set in one program: gevrek studio.
   Keys, layouts, the look, the panel, rules for windows, displays, the wallpaper: each has its page there.
2. It does not start with gevrek. You open it when you want to change something, and close it after.
   gevrek runs without it: what you set is kept in your configuration.
3. Open it: the launcher, then Tab to the row of buttons under the field. gevrek studio is the first of the three at its right.
   In a terminal, `gevrek start editor` opens it too.
4. This is gevrek studio. Its pages are on the left; the first, Overview, has this tutorial too.
   A change is tried first, and kept only when you apply it. Undo takes it back.
5. Close it again, as you close any window. (`Super+Q`)
   gevrek goes on as before. The studio is there the next time you want it.

### Where everything is (`around`, about 2 min)

Find the panel, the control centre, the list of keys, and this tutorial again.

1. The panel shows the workspaces, the windows that are open, and how the machine stands.
   Every part of it can be pressed.
2. Open the control centre. (`Super+S`)
   Sound, networks, bluetooth, the night light: each shows what is in use, and opens its list when pressed.
3. Put it away with Escape.
4. Open the list of every key. (`Super+Shift+SLASH` or `Super+F1`)
   It is the list of your own configuration: change a key in the settings, and the list says the new one.
5. That was the tour. Every lesson of it can be taken again, whenever you want.
   The launcher finds the tutorial after a >, and so does `gevrek tutorial` in a terminal. gevrek studio's first page lists the lessons.

## After the tour

Each a lesson of its own, offered in this order once the tour is taken, and taken
again whenever it is wanted.

### Layouts and the scrolling strip (`layouts`, about 2 min)

Give a workspace another way to place its windows, and know the strip.

1. A layout is the rule a workspace places its windows by. Every workspace has one of its own.
   These three are in Dwindle: each window that comes takes half the room of the one before.
2. Give this workspace a master and a stack.
   One window has the large place and the others share the side: for one thing you work on and a few you keep an eye on.
3. Now a grid.
   Every window as large as the others: for many small ones.
4. And the scrolling strip.
   The windows stand side by side, in columns, on a strip that is longer than the display. A window that comes makes no other smaller: the strip grows.
5. Go to the column on the right. (`Super+RIGHT` or `Super+L`)
   The view follows the keyboard along the strip. The wheel moves it too, with Alt and the key your shortcuts are held with.
6. Back to Dwindle.
   Which layout a workspace begins with, and what each layout can be told (the master's share, how wide a column is), is on the page Workspaces and layout of gevrek studio.

### Windows that share a place (`tabs`, about 1 min)

Join windows as tabs, go round them, and take one out again.

1. Join this window with the next one. (`Super+RIGHTBRACKET` or `Super+COMMA`)
   The two share one place now, as tabs: one is in front, the other behind it.
2. Bring the other tab to the front. (`Super+TAB`)
   The same key goes round the tabs of a place.
3. Take this window out of the tabs. (`Super+PERIOD`)
   It has a place of its own again.
4. Tabs keep what belongs together in one place: a browser and its notes, three terminals.
   One key joins a window with the one before it, another turns the tabs of a place on and off. The list of keys has them all.

### Floating windows (`floating`, about 3 min)

Place a floating window, maximize it, keep it above the others, and drag windows with the pointer.

1. Let this window float. (`Super+V`)
   It lies over the tiled ones and keeps the size it has.
2. Bring it to the middle of the display. (`Super+C`)
   A key for it, where the pointer would have to drag.
3. Maximize it. (`Super+M`)
   It fills the room the windows have, beside the panel, and keeps its frame.
4. And back. (`Super+M`)
   The same key again. A tiled window can be maximized so too, and is in its tile again afterwards.
5. Keep it above every other window. (`Super+A`)
   For what is to stay in sight: a film, a calculator. One window of a workspace can be kept so.
6. Let it go again. (`Super+A`)
   The same key.
7. With the pointer, a window is taken by its title bar; or anywhere on it, with the key your shortcuts are held with: the left button moves it, the right one makes it larger and smaller.
   With Shift held, a tiled window that is dragged trades places with the one it is let go over; without it, it goes back to its own place.
8. Put the window back among the tiled ones. (`Super+V`)
   The same key that let it float.

### Several displays (`displays`, about 2 min)

Go from display to display, and take a window along.

Needs 2 displays; without, the lesson is shown and not done.

1. Every display has workspaces of its own, and shows one of them.
   The panel of a display shows that display's workspaces.
2. Go to the next display. (`Super+Shift+DOWN` or `Super+Shift+J`)
   The keyboard goes there: to the window that last had it on that display.
3. And back. (`Super+Shift+LEFT` or `Super+Shift+H`)
   Next and before go round the displays in their order.
4. Take this window to the next display. (`Super+Ctrl+Shift+DOWN` or `Super+Ctrl+Shift+J`)
   It joins the workspace that display shows, and the keyboard goes with it.
5. Bring it back. (`Super+Ctrl+Shift+LEFT` or `Super+Ctrl+Shift+H`)
   The keys to take a window along are the keys to go, with one more held.
6. A window that is dragged to another display with the pointer belongs to that display from then on.
   Where each display lies, how it is turned and how large things are on it, is on the page Displays of gevrek studio.

### Scratchpads (`scratchpads`, about 2 min)

Call a program over the others with a key, and put it away again.

1. A scratchpad is a program kept out of sight until its key calls it: a terminal, a notebook, a player.
   One of these windows is one for the time of this lesson, and so is its key. Yours are left as they are.
2. Call the scratchpad. (`Super+Shift+Y`)
   It leaves its tile and comes over the others.
3. Put it away with the same key. (`Super+Shift+Y`)
   It is out of sight now, and its program runs on.
4. And call it once more. (`Super+Shift+Y`)
   It comes over whatever workspace is shown, as it was left.
5. Your own is made on the page Scratchpads of gevrek studio: the program, where on the display it comes and how large, and whether it goes when another window gets the keyboard.
   Then it is given a key on the page Key bindings: the command is called Toggle scratchpad.

### The panel, messages and pictures of the screen (`shell`, about 2 min)

Read what gevrek has told you, and take a picture of the screen.

1. What stands on a panel, in which order and at which edge of the display, is set on the page Panels of gevrek studio.
   A display can have several panels, or none.
2. Open what gevrek has told you. (`Super+N`)
   The newest first. A button there forgets all of it; a switch keeps new messages from showing for a while.
3. Put it away with Escape.
   A press beside it does the same.
4. The Print key, with the key your shortcuts are held with, takes a picture of a part of the screen that you mark.
   With Ctrl as well it is the whole screen, with Alt the window that has the keyboard.

### The pointer and the touchpad (`pointer`, about 2 min)

Do with the wheel, a corner of the display and the touchpad what the keys do.

1. Show the next workspace. (`Super+PAGEDOWN` or `Super+U`)
   The wheel does this too, with the key your shortcuts are held with: one notch, one workspace.
2. And back. (`Super+PAGEUP` or `Super+I`)
   With one more key held, the wheel takes the window along, or goes from window to window.
3. The pointer, left for a moment in the top left corner of a display, shows every window of the workspace at once.
   What each corner does is set on the page Mouse and gestures of gevrek studio.
4. On a touchpad, a swipe with three fingers or more can be given a command, on the same page.
   The page shows what the touchpad tells while you try a swipe on it.

### Keys, rules and the look (`settings`, about 3 min)

Try a key, a window rule and another look, and know which page of gevrek studio changes what.

1. Press the key that was made for this lesson. (`Super+Shift+B`)
   A binding is a key and a command: this one shows a message. It goes with the lesson.
2. Your own keys are on the page Key bindings of gevrek studio, and each can be another.
   The page can hear a key: press it instead of spelling it.
3. Open a calculator.
   A window rule, made for this lesson too, says that it floats: so it comes over the others, not among them.
4. A window rule says what becomes of a window when it opens: by its title, its program or its class, it floats, goes to a workspace, or gets a look of its own.
   Rules are on the page Window rules. They are asked in their order, and each shows which of the open windows it is about.
5. Give the windows more room between them.
   Only on this workspace, which goes with the tutorial.
6. And take it back.
7. Borders, the room between windows, colours and what moves how are on the pages Appearance and Animations.
   A change is tried first, on the desktop as it is, and kept only when you apply it. Undo takes it back.

### The automation graph (`graph`, about 1 min)

Know what the graph is for, and where it is drawn.

1. Beside keys and rules gevrek has a graph: boxes joined by wires that say "when this happens, do that".
   What happens is at the left: a key, a window that opens, the start. What is done follows along the wires.
2. It is drawn on the page Automation graph of gevrek studio: a wire is made by dragging from one box's pin to another's.
   A graph can be tried there before it is kept, and each box lights up as it runs.

### Locking, leaving and switching off (`session`, about 1 min)

Find the power menu and the keys that lock the screen and end the session.

1. Open the power menu. (`Super+X`)
   Lock, sign out, sleep, restart, shut down. Nothing happens until one is chosen, and those that end your work ask a second time.
2. Put it away with Escape.
   Nothing was switched off.
3. One key locks the screen at once, another switches the displays off until the next key or movement.
   The list of keys has both. When the screen locks by itself is on the page Session of gevrek studio.

### gevrek from a terminal (`terminal`, about 2 min)

Ask gevrek how things stand, and tell it what to do, from a terminal or a script.

1. Everything a key does can be said in a terminal. `gevrek state` tells what windows, workspaces and displays there are.
   With `--json` it is written for a script to read.
2. `gevrek dispatch` runs one command, given as a binding holds it: `gevrek dispatch '{"command":"toggle_floating"}'`.
   Many commands have a name of their own too: `gevrek focus-next`, `gevrek lock`. `gevrek --help` lists them.
3. `gevrek log` shows what happens while it happens: a window that opens, a workspace that is shown.
   `gevrek notify "Done"` shows a message of your own, at the end of a script.
4. `gevrek start all` and `gevrek stop all` start and stop gevrek; `gevrek status` says what runs.
   `gevrek tutorial` begins this tutorial, or goes on where it was left.

### When something goes wrong (`trouble`, about 2 min)

Know where gevrek says what is wrong, and how to get out of a corner.

1. When gevrek has something to tell (another program on the same keys, a setting it cannot keep), a yellow mark stands on the panel.
   A press on it lists what there is. `gevrek health` in a terminal says the same.
2. Open the list of every key. (`Super+Shift+SLASH` or `Super+F1`)
   A key that does not do what you expect may be bound to something else: the list says what each key does now.
3. A configuration that does not work can be taken back: the one before each change is kept, and gevrek studio's page History has them.
   The page Problems says what is wrong with the one that is open.
4. `gevrek stop all` ends gevrek and gives every window back as it was. `gevrek start all` starts it again.
   What gevrek wrote down while it ran is beside its other files: `gevrek log` shows it as it is written.
