//! The desktop app.

// No console window beside the app on Windows. Debug builds keep it for the messages.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::path::PathBuf;

use mockaw_desktop::{Launch, Places, mockoon_folders, update};
use rune::dirs::AppDirs;

/// The files named on the command line, and `--start`. Other options the system or Rune adds are
/// left alone.
fn launch() -> Launch {
    let mut launch = Launch::default();
    for argument in rune::extra_args() {
        if argument == "--start" {
            launch.start = true;
        } else if !argument.starts_with('-') {
            let file = std::path::absolute(argument).unwrap_or_else(|_| PathBuf::from(argument));
            launch.files.push(file);
        }
    }
    launch
}

fn main() {
    // First: an update that is being installed waits to hear that this process started.
    rune::handoff::Handoff::new().init();
    #[cfg(windows)]
    mockaw_desktop::install::run_if_asked();
    update::run_if_asked();
    // `rune-update` runs a downloaded version with this before it installs it.
    if std::env::args_os().nth(1).is_some_and(|a| a == "--version") {
        println!("mockaw {} (stable)", env!("CARGO_PKG_VERSION"));
        return;
    }
    mockaw_server::raise_open_file_limit();
    let places = Places {
        data: AppDirs::new(mockaw_desktop::APP_ID).map(|dirs| dirs.data().to_path_buf()),
        mockoon: mockoon_folders(std::env::consts::OS, |name| std::env::var_os(name)),
        update: std::env::current_exe().ok().and_then(update::source_of),
    };
    #[cfg(windows)]
    if let (Ok(exe), Some(data)) = (std::env::current_exe(), &places.data) {
        mockaw_desktop::terminal::windows::add_at_start(exe, data.clone());
    }
    // Linux matches the window to the installed desktop entry, and so to its icon, by this.
    rune::set_app_id(mockaw_desktop::APP_ID);
    mockaw_desktop::app(places, launch).run();
}
