//! The user's `Path` on Windows, where the setup file puts the `mockaw` command into `bin`.

use std::borrow::Cow;
use std::os::windows::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::{env, io, thread};

use winreg::enums::{HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, RegType};
use winreg::{RegKey, RegValue};

use super::{add_entry, add_once, forget_added, remove_entry};

/// The key of the user's own variables, under `HKEY_CURRENT_USER`.
const ENVIRONMENT: &str = "Environment";

/// A variable of no use but to be set, which makes `setx` tell running programs.
const CHANGED: &str = "MockawPathChanged";

/// Starts a program without a console window.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Tells running programs that the user's variables changed, so that new terminals see `Path`
/// without signing out.
fn tell_programs() -> io::Result<()> {
    // `setx` sends the message: sending it ourselves takes `unsafe` code.
    let system = env::var_os("SystemRoot").ok_or_else(|| io::Error::other("no SystemRoot"))?;
    // By its whole path, as a bare name is searched for in the app's own folder first.
    let set = Command::new(Path::new(&system).join(r"System32\setx.exe"))
        .args([CHANGED, ""])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .and_then(|status| {
            let failed = || io::Error::other(format!("setx failed: {status}"));
            status.success().then_some(()).ok_or_else(failed)
        });
    // Also after a failure, which may have come after the variable was set.
    let removed = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(ENVIRONMENT, KEY_SET_VALUE)
        .and_then(|key| key.delete_value(CHANGED));
    let removed = match removed {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    };
    set.and(removed)
}

/// The text of a `Path` value, if it can be written back without losing anything.
fn text_of(value: &RegValue) -> io::Result<String> {
    let refused = |why| Err(io::Error::new(io::ErrorKind::InvalidData, why));
    if !matches!(value.vtype, RegType::REG_SZ | RegType::REG_EXPAND_SZ) {
        return refused("Path is not a text");
    }
    let (pairs, odd) = value.bytes.as_chunks::<2>();
    let units: Vec<u16> = pairs.iter().map(|&pair| u16::from_le_bytes(pair)).collect();
    let Ok(text) = String::from_utf16(&units) else {
        return refused("Path is not valid UTF-16");
    };
    let text = text.trim_end_matches('\0');
    if !odd.is_empty() || text.contains('\0') {
        return refused("Path is damaged");
    }
    Ok(text.to_owned())
}

/// Changes the value `Path` of `key`, under `HKEY_CURRENT_USER`, to what `edit` makes of it, and
/// tells running programs. The value keeps its type. Nothing is written over what cannot be read.
pub fn edit_path(key: &str, edit: impl FnOnce(&str) -> Option<String>) -> io::Result<()> {
    let access = KEY_QUERY_VALUE | KEY_SET_VALUE;
    let key = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(key, access)?;
    let (text, vtype) = match key.get_raw_value("Path") {
        Ok(value) => (text_of(&value)?, value.vtype),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            (String::new(), RegType::REG_EXPAND_SZ)
        }
        Err(error) => return Err(error),
    };
    let Some(text) = edit(&text) else {
        return Ok(());
    };
    let units = text.encode_utf16().chain([0]);
    let bytes = Cow::Owned(units.flat_map(u16::to_le_bytes).collect());
    key.set_raw_value("Path", &RegValue { bytes, vtype })?;
    tell_programs()
}

/// `folder` as a `Path` entry.
fn entry_of(folder: &Path) -> io::Result<&str> {
    let text = folder.to_str().filter(|text| !text.contains(';'));
    text.ok_or_else(|| io::Error::other("the install folder cannot be named in Path"))
}

/// At a start of the app installed in the folder of `exe`: puts its `bin` into `Path`, once, on a
/// thread of its own. Only for what the setup file installed, and it never stops the app.
pub fn add_at_start(exe: PathBuf, data: PathBuf) {
    thread::spawn(move || {
        let Some(bin) = exe.parent().map(|root| root.join("bin")) else {
            return;
        };
        if !crate::update::installed_by_setup(&exe) || !bin.join("mockaw.exe").is_file() {
            return;
        }
        let added = add_once(&data, || {
            let bin = entry_of(&bin)?;
            edit_path(ENVIRONMENT, |path| add_entry(path, bin))
        });
        if let Err(error) = added {
            eprintln!("mockaw: cannot add {} to Path: {error}", bin.display());
        }
    });
}

/// Takes the `bin` of the app installed in `root` out of `Path`, as uninstalling does.
pub(crate) fn remove_at_uninstall(root: &Path, data: Option<&Path>) -> io::Result<()> {
    let bin = root.join("bin");
    // First: Rune gives this a limited time, and telling running programs can hang. With the
    // marker left, an install later would never add the command.
    let forgotten = data.map_or(Ok(()), forget_added);
    let removed =
        entry_of(&bin).and_then(|bin| edit_path(ENVIRONMENT, |path| remove_entry(path, bin)));
    forgotten.and(removed)
}
