//! What the machine is told to do by a word: the bin emptied, dark or
//! light, disks let go. Each by the system's own programs.

use std::path::Path;
use std::process::{Command, Stdio};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Do {
    EmptyBin,
    DarkOrLight,
    HiddenFiles,
    ShowDesktop,
    EjectDisks,
    ScreenSaver,
}

impl Do {
    /// Every one this system can be told, by its name, and what it says of
    /// itself.
    pub fn all() -> impl Iterator<Item = (Do, &'static str, &'static str)> {
        [
            (
                Do::EmptyBin,
                "Empty the bin",
                "What is in it is gone for good",
            ),
            (
                Do::DarkOrLight,
                "Dark or light",
                "Programs go dark, or light again",
            ),
            (
                Do::HiddenFiles,
                "Hidden files",
                "Shown among the others, or hidden again",
            ),
            (
                Do::ShowDesktop,
                "Show the desktop",
                "Every window out of the way, or back",
            ),
            (
                Do::EjectDisks,
                "Eject every disk",
                "Sticks and cards can then be pulled out",
            ),
            (Do::ScreenSaver, "Screen saver", "Started now"),
        ]
        .into_iter()
        .filter(|(what, ..)| !command_for(*what).is_empty())
    }

    /// Whether it cannot be taken back.
    pub fn is_final(self) -> bool {
        self == Do::EmptyBin
    }
}

/// The program and its arguments; empty: this system has no way.
fn command_for(what: Do) -> Vec<&'static str> {
    if cfg!(windows) {
        let script = match what {
            Do::EmptyBin => "Clear-RecycleBin -Force -ErrorAction Stop",
            // (Programs that run are told, as the system's settings do it.)
            Do::DarkOrLight => {
                "$k='HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize'; \
                 $v=1-[int](Get-ItemProperty $k).AppsUseLightTheme; \
                 Set-ItemProperty $k AppsUseLightTheme $v -Type DWord; \
                 Set-ItemProperty $k SystemUsesLightTheme $v -Type DWord; \
                 $t=Add-Type -Name N -Namespace G -PassThru -MemberDefinition \
                 '[DllImport(\"user32.dll\",CharSet=CharSet.Unicode)] public static extern IntPtr \
                 SendMessageTimeout(IntPtr h,uint m,IntPtr w,string l,uint f,uint t,out IntPtr r);'; \
                 $r=[IntPtr]::Zero; \
                 [void]$t::SendMessageTimeout([IntPtr]0xffff,0x1a,[IntPtr]::Zero,'ImmersiveColorSet',2,1000,[ref]$r)"
            }
            Do::HiddenFiles => {
                "$k='HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced'; \
                 Set-ItemProperty $k Hidden (3-[int](Get-ItemProperty $k).Hidden) -Type DWord; \
                 (New-Object -ComObject Shell.Application).Windows() | ForEach-Object { $_.Refresh() }"
            }
            Do::ShowDesktop => "(New-Object -ComObject Shell.Application).ToggleDesktop()",
            Do::EjectDisks => {
                "$s=(New-Object -ComObject Shell.Application).Namespace(17); \
                 Get-CimInstance Win32_LogicalDisk -Filter 'DriveType=2' | \
                 ForEach-Object { $s.ParseName($_.DeviceID).InvokeVerb('Eject') }; Start-Sleep 1"
            }
            Do::ScreenSaver => {
                "$s=(Get-ItemProperty 'HKCU:\\Control Panel\\Desktop').'SCRNSAVE.EXE'; \
                 if (-not $s) { throw 'No screen saver is chosen in the settings of Windows' }; \
                 Start-Process $s /s"
            }
        };
        return vec![
            "powershell.exe",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            script,
        ];
    }
    if cfg!(target_os = "macos") {
        return match what {
            Do::EmptyBin => vec!["osascript", "-e", "tell application \"Finder\" to empty trash"],
            Do::DarkOrLight => vec![
                "osascript",
                "-e",
                "tell application \"System Events\" to tell appearance preferences to set dark mode to not dark mode",
            ],
            Do::HiddenFiles => vec![
                "sh",
                "-c",
                "v=$(defaults read com.apple.finder AppleShowAllFiles 2>/dev/null); \
                 case \"$v\" in 1|true|TRUE|YES) v=false;; *) v=true;; esac; \
                 defaults write com.apple.finder AppleShowAllFiles -bool $v; killall Finder",
            ],
            Do::ShowDesktop => vec!["open", "-a", "Mission Control", "--args", "1"],
            Do::EjectDisks => vec![
                "osascript",
                "-e",
                "tell application \"Finder\" to eject (every disk whose ejectable is true)",
            ],
            Do::ScreenSaver => vec!["open", "-a", "ScreenSaverEngine"],
        };
    }
    match what {
        Do::EmptyBin => vec!["gio", "trash", "--empty"],
        Do::DarkOrLight => vec![
            "sh",
            "-c",
            "s=org.gnome.desktop.interface; case $(gsettings get $s color-scheme) in \
             *dark*) v=prefer-light;; *) v=prefer-dark;; esac; gsettings set $s color-scheme $v",
        ],
        Do::HiddenFiles => vec![
            "sh",
            "-c",
            "s=org.gtk.gtk4.Settings.FileChooser; case $(gsettings get $s show-hidden) in \
             true) v=false;; *) v=true;; esac; gsettings set $s show-hidden $v",
        ],
        Do::EjectDisks => vec![
            "sh",
            "-c",
            "lsblk -nrpo NAME,RM,MOUNTPOINT | while read -r n r m; do \
             [ \"$r\" = 1 ] && [ -n \"$m\" ] && udisksctl unmount -b \"$n\"; done; true",
        ],
        // (gevrek's own commands move windows there, and there is no
        // screen saver beside the lock screen.)
        Do::ShowDesktop | Do::ScreenSaver => Vec::new(),
    }
}

fn finish(mut command: Command, what: &str) -> Result<(), String> {
    command.stdin(Stdio::null());
    let output = crate::quiet(&mut command)
        .output()
        .map_err(|error| format!("{what}: {error}"))?;
    if output.status.success() {
        return Ok(());
    }
    let why = crate::text::one_line(&String::from_utf8_lossy(&output.stderr));
    Err(format!(
        "{what}: {}",
        why.chars().take(300).collect::<String>()
    ))
}

pub fn carry_out(what: Do) -> Result<(), String> {
    let words = command_for(what);
    let Some((program, arguments)) = words.split_first() else {
        return Err("This system has no way to do that".to_string());
    };
    let name = Do::all()
        .find(|(known, ..)| *known == what)
        .map_or("", |(_, name, _)| name);
    let mut command = Command::new(program);
    command.args(arguments);
    finish(command, name)
}

/// Put a file or a folder into the bin. (Its path goes beside the script,
/// never into it: a name may hold anything.)
pub fn to_bin(path: &Path) -> Result<(), String> {
    let mut command;
    if cfg!(windows) {
        command = Command::new("powershell.exe");
        command.env("GEVREK_TO_BIN", path).args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "$ErrorActionPreference='Stop'; Add-Type -AssemblyName Microsoft.VisualBasic; \
             $p=$env:GEVREK_TO_BIN; $f=[Microsoft.VisualBasic.FileIO.FileSystem]; \
             if (Test-Path -LiteralPath $p -PathType Container) \
             { $f::DeleteDirectory($p,'OnlyErrorDialogs','SendToRecycleBin') } \
             else { $f::DeleteFile($p,'OnlyErrorDialogs','SendToRecycleBin') }",
        ]);
    } else if cfg!(target_os = "macos") {
        command = Command::new("osascript");
        command
            .args(["-e", "on run argv", "-e"])
            .arg("tell application \"Finder\" to delete (POSIX file (item 1 of argv) as alias)")
            .args(["-e", "end run", "--"])
            .arg(path);
    } else {
        command = Command::new("gio");
        command.args(["trash", "--"]).arg(path);
    }
    finish(
        command,
        &format!("{} was not put into the bin", path.display()),
    )
}

/// Show a file in the program that shows folders.
pub fn show(path: &Path) -> Result<(), String> {
    let mut command;
    if cfg!(windows) {
        command = Command::new("explorer.exe");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // (Explorer reads its own quotes: one text for all of it. No
            // name on Windows has a quote in it.)
            command.raw_arg(format!("/select,\"{}\"", path.display()));
        }
    } else if cfg!(target_os = "macos") {
        command = Command::new("open");
        command.arg("-R").arg(path);
    } else {
        command = Command::new("xdg-open");
        command.arg(path.parent().unwrap_or(path));
    }
    // (Explorer ends with 1 also where it did as it was told.)
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("{} cannot be shown: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_cannot_be_taken_back_is_asked_twice() {
        for (what, name, says) in Do::all() {
            assert!(!name.is_empty() && !says.is_empty());
            assert_eq!(what.is_final(), what == Do::EmptyBin);
        }
        assert!(Do::all().count() >= 4);
    }

    #[test]
    fn a_file_goes_into_the_bin_and_one_that_is_not_there_is_told() {
        let folder = std::env::temp_dir().join(format!("gevrek-bin-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        assert!(to_bin(&folder.join("nothing.txt")).is_err());
        // (Only where there is a bin to try it with: not on a build server.)
        if cfg!(windows) {
            let file = folder.join("it's $a [1].txt");
            std::fs::write(&file, "x").unwrap();
            to_bin(&file).unwrap();
            assert!(!file.exists());
        }
        let _ = std::fs::remove_dir_all(folder);
    }
}
