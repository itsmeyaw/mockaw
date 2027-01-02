//! How terminals find the `mockaw` command that comes with the app.

mod mac;
#[cfg(windows)]
pub mod windows;

use std::path::Path;
use std::{fs, io};

pub use mac::{SCRIPT, bundled, install, must_move};
pub(crate) use mac::{bundled_here, install_here};

/// Whether the `Path` entry `entry` is `folder`, however it is written.
fn is_folder(entry: &str, folder: &str) -> bool {
    let bare = |text: &str| text.trim_matches('"').trim_end_matches('\\').to_lowercase();
    bare(entry) == bare(folder)
}

/// `path`, a Windows `Path`, with `folder` added. `None` if it is there already.
pub fn add_entry(path: &str, folder: &str) -> Option<String> {
    if path.split(';').any(|entry| is_folder(entry, folder)) {
        return None;
    }
    // A `Path` that ends in `;` still does, so that taking the folder out gives it back as it was.
    Some(if path.is_empty() {
        folder.to_owned()
    } else if path.ends_with(';') {
        format!("{path}{folder};")
    } else {
        format!("{path};{folder}")
    })
}

/// `path` without `folder`, every other entry as it was. `None` if it is not there.
pub fn remove_entry(path: &str, folder: &str) -> Option<String> {
    let entries = path.split(';');
    let kept: Vec<&str> = entries.clone().filter(|e| !is_folder(e, folder)).collect();
    (kept.len() < entries.count()).then(|| kept.join(";"))
}

/// The file in the app's data folder that says `Path` has been changed.
const ADDED: &str = "added-to-path";

/// Runs `add` unless it worked before. A user who takes the entry out does not get it back.
pub fn add_once(data: &Path, add: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
    let marker = data.join(ADDED);
    if marker.try_exists()? {
        return Ok(());
    }
    add()?;
    fs::create_dir_all(data)?;
    fs::write(marker, "")
}

/// Lets the next [`add_once`] add again.
pub fn forget_added(data: &Path) -> io::Result<()> {
    match fs::remove_file(data.join(ADDED)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}
