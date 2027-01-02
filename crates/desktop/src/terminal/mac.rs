//! macOS, where the command is inside the app and a link makes terminals find it.

use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::{fs, process};

use crate::state::Install;
use crate::update::{self, Machine};

/// Where terminals look for it.
const LINK: &str = "/usr/local/bin/mockaw";

/// How a link of ours ends, wherever the app is.
const OURS: &str = "Mockaw.app/Contents/Helpers/mockaw";

/// Links `$2` to `$1`, as the administrator. It looks at the place again, so that nothing but a
/// link of ours is ever replaced.
pub const SCRIPT: &str = r#"
if [ -L "$2" ]; then
    case "$(readlink "$2")" in
        */Mockaw.app/Contents/Helpers/mockaw) ;;
        *) echo "$2 is not Mockaw's" >&2; exit 1 ;;
    esac
elif [ -e "$2" ]; then
    echo "$2 is not Mockaw's" >&2
    exit 1
fi
mkdir -p "$(dirname "$2")" && ln -sfn "$1" "$2"
"#;

/// The command inside the app that `machine` runs, which the user can have terminals find. `None`
/// on other systems, outside an app, and for a Homebrew install, which links it itself.
pub fn bundled(machine: Machine<'_>) -> Option<PathBuf> {
    if machine.os != "macos" || update::install_of(machine) == Install::Homebrew {
        return None;
    }
    let is_app = |path: &&Path| path.extension().is_some_and(|e| e == "app");
    let app = machine.exe.ancestors().find(is_app)?;
    let command = app.join("Contents/Helpers/mockaw");
    command.is_file().then_some(command)
}

/// [`bundled`] for this process.
pub(crate) fn bundled_here() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    bundled(Machine {
        os: std::env::consts::OS,
        exe: &exe,
        appimage: None,
        homebrew: &update::homebrew(),
        installed_by_setup: false,
    })
}

/// Whether the app of `command` does not stay where it is: macOS moved it to a temporary place, or
/// it runs from a disk image. A folder this user cannot write, as Applications can be, is fine.
pub fn must_move(command: &Path, read_only: impl FnOnce() -> bool) -> bool {
    command
        .components()
        .any(|c| c.as_os_str() == "AppTranslocation")
        || (command.starts_with("/Volumes") && read_only())
}

/// Whether nothing can be written to the disk that holds the app of `command`.
fn read_only(command: &Path) -> bool {
    // The folder the app is in: `<folder>/Mockaw.app/Contents/Helpers/mockaw`.
    let Some(folder) = command.ancestors().nth(4) else {
        return false;
    };
    let probe = folder.join(format!(".mockaw-probe-{}", process::id()));
    match fs::File::create_new(&probe) {
        Ok(_) => {
            drop(fs::remove_file(probe));
            false
        }
        Err(error) => error.kind() == ErrorKind::ReadOnlyFilesystem,
    }
}

fn replace(command: &Path, link: &Path) -> io::Result<()> {
    match fs::remove_file(link) {
        Err(error) if error.kind() != ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    #[cfg(unix)]
    return std::os::unix::fs::symlink(command, link);
    #[cfg(windows)]
    return std::os::windows::fs::symlink_file(command, link);
}

/// Makes `link` a link to `command`, through `privileged` where that needs the administrator.
/// Gives what to tell the user, or `None` if they cancelled.
pub fn install(
    command: &Path,
    link: &Path,
    privileged: impl FnOnce(&Path, &Path) -> Result<bool, String>,
) -> Result<Option<String>, String> {
    if must_move(command, || read_only(command)) {
        let words = "Move Mockaw to Applications first, then install the command from there.";
        return Err(words.to_owned());
    }
    let shown = link.display();
    let left = "It was left as it is, and the command was not installed.";
    if link.symlink_metadata().is_ok() {
        match fs::read_link(link) {
            Ok(target) if target == command => {
                return Ok(Some("The mockaw command is already installed.".to_owned()));
            }
            Ok(target) if target.ends_with(OURS) => {}
            Ok(target) => {
                let target = target.display();
                return Err(format!("{shown} already links to {target}. {left}"));
            }
            Err(_) => return Err(format!("{shown} is there and is not Mockaw's. {left}")),
        }
    }
    let failed = |why: String| format!("Cannot install the mockaw command: {why}");
    let done = match replace(command, link) {
        Ok(()) => true,
        // The folder is missing, or only the administrator may write to it.
        Err(error)
            if matches!(
                error.kind(),
                ErrorKind::NotFound | ErrorKind::PermissionDenied
            ) =>
        {
            privileged(command, link).map_err(failed)?
        }
        Err(error) => return Err(failed(error.to_string())),
    };
    let words = "The mockaw command is installed. Open a new terminal to use it.";
    Ok(done.then(|| words.to_owned()))
}

/// Runs [`SCRIPT`] with the administrator's rights, for which macOS asks for the password. `false`
/// if the user cancels.
fn as_administrator(command: &Path, link: &Path) -> Result<bool, String> {
    // The paths are arguments, never parts of a script.
    let script = [
        "on run argv",
        "do shell script \"/bin/sh -c \" & quoted form of (item 1 of argv) & \" sh \" & \
         quoted form of (item 2 of argv) & \" \" & quoted form of (item 3 of argv) \
         with administrator privileges",
        "end run",
    ];
    let mut osascript = process::Command::new("/usr/bin/osascript");
    for line in script {
        osascript.args(["-e", line]);
    }
    let output = osascript.arg(SCRIPT).arg(command).arg(link).output();
    let output = output.map_err(|error| error.to_string())?;
    let said = String::from_utf8_lossy(&output.stderr);
    if output.status.success() {
        Ok(true)
    } else if said.contains("(-128)") {
        Ok(false)
    } else {
        Err(said.trim().to_owned())
    }
}

/// [`install`] where terminals look, asking for the password if that folder needs it.
pub(crate) fn install_here(command: &Path) -> Result<Option<String>, String> {
    install(command, Path::new(LINK), as_administrator)
}
