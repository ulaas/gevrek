# The remote desktop

gevrek shows this desktop to a VNC viewer on another machine and takes its
keyboard, mouse and clipboard. It is off until you switch it on. Any VNC
viewer will do; gevrek studio is not one, it only sets this up.

## Switch it on

1. gevrek studio, page "Remote desktop": set a password (or have one made up)
   and switch it on. Apply and keep the change.
2. The page then says what to type into the viewer, and the fingerprint of the
   certificate.
3. Connect. With TigerVNC the line is encrypted by itself; it asks once
   whether the certificate is right: it is when it has the fingerprint the page
   shows. Any user name will do.

On Windows the firewall asks once whether `gevrek-remote` may be reached.

Without the studio: `gevrek-remote --set-password` reads a password from its
input, and `desktop.remote.enabled` in the configuration switches it on.

## Settings (`desktop.remote`)

| Setting | What it does | At first |
| --- | --- | --- |
| `enabled` | On or off | `false` |
| `view_only` | Viewers see, and touch nothing | `false` |
| `clipboard` | What is copied on one side can be pasted on the other | `true` |
| `max_fps` | At most this many pictures a second | `60` |
| `windows` | gevrek on another machine may show single windows of this one, and start programs here | `false` |
| `notifications` | gevrek on another machine that shows windows of this one shows its notifications too | `true` |
| `reach` | Who is let to the door: `this_machine`, `local_network`, `anywhere` | `local_network` |
| `port` | The port with all displays | `5900` |
| `display_ports` | One more port for each display, after the first | `false` |
| `allow_unencrypted` | Also let in viewers that cannot encrypt | `false` |

## Several displays

The port shows all displays, laid out as they stand here; a viewer that knows
of several screens (TigerVNC, in full screen) puts each on one of its own. With
`display_ports` each display also has a port of its own, for one viewer window
to each.

## Windows of another machine

gevrek can show single windows of another machine that runs gevrek among its
own: the program runs there, the window is here, and is tiled and moved like
any other.

A machine shows its whole desktop or single windows, not both at a time. While
nobody is connected either may begin; the first decides, and the other is told
so until the last one of that sort has gone. (`gevrek remote windows`,
`programs` and the like count as windows for the moment they take.)

On the machine whose windows are to be shown: switch the remote desktop on, and
"Windows" with it. On the one that shows them: gevrek studio, page "Remote
desktop", "Add a machine". It asks for the address, and then either

- for the **code** that "Add by a code" shows on the page of the other machine:
  eight letters, of use once and for five minutes. Nothing has to be compared
  and no password typed: each side shows that it knows the code without saying
  it, so nobody in between has use of it; or
- it shows the certificate's fingerprint, to be compared with the page there, and
  asks for the password.

Then:

- **The panel's module "Remote windows"** (gevrek studio, page "Panels") lists
  what is open on each machine. A press shows a window here or hides it again;
  the cross closes the program's window there. It is connected only while the
  list is open.
- **The launcher** finds the programs of a machine after its name: `desk fire`.
  Tab completes the name. Enter starts the program there and shows it here.

The same in a terminal:

```sh
gevrek remote add desk 192.168.1.20   # asks for the fingerprint and the password
gevrek remote pair                    # there: shows a code
gevrek remote add desk 192.168.1.20 --code   # here: asks for it, nothing else
gevrek remote windows desk            # what is open there
gevrek remote open desk mail          # by its number, or a part of its title
gevrek remote programs desk
gevrek remote start desk firefox      # starts it there and shows it here
gevrek remote hide desk mail          # hides it here
gevrek remote close desk mail         # closes the program's window there
gevrek remote send desk notes.pdf site/      # into its folder for downloads
gevrek remote get desk ~/report.pdf   # into the one here, or --into a folder

gevrek remote machines                # those that are known
gevrek remote try desk                # whether it answers and lets this one in
gevrek remote rename desk office
gevrek remote address desk 192.168.1.30
gevrek remote fingerprint 192.168.1.20
gevrek remote forget desk             # here, and this machine there
```

- Closing the window here only hides it: the program goes on there, and `open`
  shows it again.
- The window there is made as large as the one here. Where gevrek there had it
  tiled, it floats meanwhile.
- **Files** that are dropped on the window here go to the other machine, into
  its folder for downloads; the title says how far they are, and a notification
  where they are. Nothing there is written over. (On Wayland a window of this
  kind is not told of what is dropped on it: `gevrek remote send` there.)
- **Notifications** that arrive there are shown here too while a window of that
  machine is. (From Windows these are gevrek's own, `gevrek notify`: the system
  keeps other programs' to itself. Those that came from a third machine are not
  passed on.)
- Behind the title stands how long the line takes there and back, where that is
  felt (from 30 milliseconds on).
- When the line goes, the window stays and comes back by itself.
- A machine that shows another certificate later is told nothing. If it was set
  up anew, add it again (the key on its line in gevrek studio).
- The windows shown here end with gevrek.
- What is copied here is offered to the other machine while its window has the
  keyboard; what is copied there comes here. (Linux: where the compositor has
  the data control protocol, as gevrek's.)

### Who may: the clients

The password is used once, to add a machine. Each machine added gets a key of
its own, kept where the remote desktop's password is, and stands on the page
"Remote desktop" of the other one, under "Clients". There it can be

- switched off and on again,
- renamed,
- removed: it then has to be added again.

All of it is felt at once, also by windows that are being shown. Another
password changes nothing for clients that were added; whoever came by the old
one has to go. A key is for windows alone, not for the desktop.

"Connected now" on the same page disconnects whoever is there (they may come
again), and blocks the address of an ordinary VNC viewer. A machine that was
added before there were keys gets one by itself the next time it connects; with
an older gevrek on the other side the password is kept instead.

What is not there yet:

- **Windows of a Linux machine** are shown, and take no keys, mouse or size yet.
- Menus and dialogs that are windows of their own are not shown with their
  window.
- The pointer keeps its ordinary shape over the window.
- A Windows machine has one keyboard focus and one pointer. A click or a key
  from afar brings the window to the front there, which whoever sits there
  notices.

## What is safe and what is not

- Nothing listens without a password. Wrong guesses are made to wait longer
  each time.
- The password is not in the configuration: Windows locks it to your user
  (DPAPI), on Linux it is a file only your user can read.
- `allow_unencrypted` is for viewers that know no VeNCrypt. Everything then goes
  over the line in the open, and only the password's first eight letters count.
- For a way in from outside, a VPN or a tunnel through SSH (with `reach` at
  `this_machine`) is better than a port open to everybody.
- While a viewer is connected a notice says so.

## What it cannot do

- **Windows:** the lock screen, the questions of an administrator's consent, and
  typing into windows of programs that run as an administrator. Windows keeps
  those from every ordinary program.
- **macOS:** it is not there. macOS has its own, under Sharing.
- There is no sound. Files are carried by gevrek, not for a VNC viewer.
