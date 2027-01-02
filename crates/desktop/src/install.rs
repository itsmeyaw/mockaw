//! Installing and uninstalling on Windows, with Rune's per-user installer.

use std::path::PathBuf;
use std::sync::Arc;

use mockaw_core::APP_ID;
use rune::dirs::AppDirs;
use rune_update::win_install::cli::{WinInstallHostOptions, run_if_asked_with_options};

use crate::terminal::windows::remove_at_uninstall;

fn data() -> Option<PathBuf> {
    AppDirs::new(APP_ID).map(|dirs| dirs.data().to_path_buf())
}

/// Installs or uninstalls and ends the process, if it was started for that. Otherwise returns.
pub fn run_if_asked() {
    let options = WinInstallHostOptions::new().with_before_remove(Arc::new(|context| {
        // Rune logs the error and goes on uninstalling.
        remove_at_uninstall(context.root, data().as_deref()).map_err(|error| error.to_string())
    }));
    run_if_asked_with_options(|| Some(crate::product::product()), data, options);
}
