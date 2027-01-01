# What gevrek is not

Read this before you put it on a machine you work on: it is quicker than
finding out.

**It is not finished.** It is young, and much of it was held by tests before
it was seen on a desktop. Keep the way out in mind: `gevrek stop all` puts
every window back. What is open is written down in [ROADMAP.md](ROADMAP.md).

**It is not the same on every system.** On Linux it is the whole session, a
Wayland compositor of its own. On Windows and macOS it arranges the windows of
the desktop that is there, which stays: what that desktop keeps to itself (its
secure screens, its own gestures, when a window is drawn) gevrek cannot
change. [CAPABILITY_MATRIX.md](CAPABILITY_MATRIX.md) says who has what. macOS
has the least of the three.

**It is not an X11 window manager.** On Linux it does not run on an X server.
X11 programs run through Xwayland.

**It is not a whole operating system's desktop.** It has a panel, a launcher,
notifications, a lock and a login. It brings no office, no mail, no browser,
and on Linux no software centre and no tool for users or printers.

**It is not a file manager or a terminal.** The launcher finds files and zones
show them on the desktop; to work in them, use a program for it. Sessions and
split panes of a terminal are a terminal's (gevrek works together with beacon).

**It is not made for HDR, nor for tearing.** Colours are those of an ordinary
display, and on Linux a picture always waits for the display.
[GAMES.md](GAMES.md) says what there is for games.

**It is not a service.** There is no account, nothing is counted, and your
settings are sent nowhere ([SYNC.md](SYNC.md) says how to take them along
yourself). It does ask other machines for some things: a newer version
(`gevrek update --automatic off`), and what you ask the launcher about, such as
the weather (`"online": false`). The remote desktop is off until you turn it on.

**It is not a guard.** A program you start can do what you can do. On Linux a
program in a sandbox is kept from other windows' pictures and keys
([the guide](GUIDE.md#programs-in-a-sandbox-on-linux)); one outside a sandbox
is not. A window kept out of pictures is kept out of pictures the system takes,
and not from somebody with a camera.

**It is not a language to program in.** The configuration is one JSON file that
the studio writes too. Automations are a graph of nodes, and programs in any
language can listen and answer
([External extensions](GUIDE.md#external-extensions)); there are no plugins
inside gevrek itself.

**It is not written for one taste only.** But it does have one: windows that
share the display and keys that reach all of it. Who wants windows to lie as
they fall can have that (the Floating and Space layouts), and may still be
happier with what the system brings.
