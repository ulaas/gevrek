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

On the machine whose windows are to be shown: switch the remote desktop on, and
"Single windows" (`windows`) with it. On the one that shows them:

```sh
gevrek remote add desk 192.168.1.20   # asks for the fingerprint and the password
gevrek remote windows desk            # what is open there
gevrek remote open desk mail          # by its number, or a part of its title
gevrek remote programs desk
gevrek remote start desk firefox      # starts it there and shows it here
gevrek remote close desk mail         # closes the program's window there
```

- Closing the window here only hides it: the program goes on there, and `open`
  shows it again.
- The window there is made as large as the one here. Where gevrek there had it
  tiled, it floats meanwhile.
- When the line goes, the window stays and comes back by itself.
- The password and the certificate's fingerprint are kept beside gevrek's state,
  as the remote desktop's own password is. A machine that shows another
  certificate later is not told the password.
- What is copied here is offered to the other machine while its window has the
  keyboard; what is copied there comes here. (Linux: where the compositor has
  the data control protocol, as gevrek's.)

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
- There is no sound, and no files are carried.
