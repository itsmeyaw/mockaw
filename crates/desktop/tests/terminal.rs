//! How terminals find the `mockaw` command.

#[expect(dead_code, reason = "shared with the other tests")]
mod common;

use std::io;

use common::Folder;
use mockaw_desktop::terminal::{add_entry, add_once, forget_added, remove_entry};

const BIN: &str = r"C:\Users\ann\AppData\Local\Programs\Mockaw\bin";

#[test]
fn the_folder_is_added_after_the_other_entries_which_stay_as_they_are() {
    let tools = r"%USERPROFILE%\tools;C:\Program Files\x";
    for (path, added) in [
        (String::new(), BIN.to_owned()),
        (tools.to_owned(), format!("{tools};{BIN}")),
        // A Path that ends in `;` still does.
        (format!("{tools};"), format!("{tools};{BIN};")),
        (";".to_owned(), format!(";{BIN};")),
    ] {
        assert_eq!(add_entry(&path, BIN), Some(added), "{path}");
    }
}

#[test]
fn a_folder_that_is_there_is_not_added_again() {
    for path in [
        BIN.to_owned(),
        format!(r"C:\a;{BIN};C:\b"),
        BIN.to_uppercase(),
        format!(r"{BIN}\"),
        format!("\"{BIN}\""),
        format!("\"{}\\\"", BIN.to_lowercase()),
    ] {
        assert_eq!(add_entry(&path, BIN), None, "{path}");
    }
}

#[test]
fn the_folder_is_taken_out_wherever_it_is_and_nothing_else_is() {
    for (path, left) in [
        (BIN.to_owned(), String::new()),
        (format!(r"{BIN};%A%\x;C:\b"), r"%A%\x;C:\b".to_owned()),
        (format!(r"%A%\x;{BIN};C:\b"), r"%A%\x;C:\b".to_owned()),
        (format!(r"%A%\x;C:\b;{BIN}"), r"%A%\x;C:\b".to_owned()),
        // What another wrote stays: empty entries, quotes and a `;` between quotes.
        (format!(r#";"C:\a;b";;{BIN};"#), r#";"C:\a;b";;"#.to_owned()),
        (
            format!("\"{}\\\";C:\\b", BIN.to_uppercase()),
            r"C:\b".to_owned(),
        ),
    ] {
        assert_eq!(remove_entry(&path, BIN), Some(left), "{path}");
    }
    assert_eq!(remove_entry(r"C:\a;C:\b", BIN), None);
    assert_eq!(remove_entry("", BIN), None);
}

#[test]
fn adding_and_taking_out_gives_the_path_as_it_was() {
    for path in ["", ";", r"C:\a", r"C:\a;", r"%A%\x;;C:\b"] {
        let added = add_entry(path, BIN).expect("not there yet");
        assert_eq!(remove_entry(&added, BIN).as_deref(), Some(path), "{path}");
    }
}

#[test]
fn the_folder_is_added_once_and_again_only_after_it_was_forgotten() {
    let folder = Folder::new();
    let data = folder.0.join("data");
    let mut calls = 0;
    let mut start = |fails: bool| {
        add_once(&data, || {
            calls += 1;
            if fails {
                return Err(io::Error::other("refused"));
            }
            Ok(())
        })
    };
    // Tried again at the next start after it did not work, and never once it did.
    assert!(start(true).is_err());
    start(false).expect("added");
    start(false).expect("nothing to do");
    forget_added(&data).expect("forgotten");
    forget_added(&data).expect("nothing to forget");
    start(false).expect("added again");
    assert_eq!(calls, 3);
}

/// The registry, under a key of its own, and an update of a folder whose command runs.
#[cfg(windows)]
mod windows {
    use std::borrow::Cow;
    use std::fs;
    use std::path::Path;
    use std::process::{Command, Stdio};
    use std::sync::{Mutex, MutexGuard, PoisonError};

    use mockaw_desktop::terminal::windows::edit_path;
    use mockaw_desktop::terminal::{add_entry, remove_entry};
    use rune_update::windows::receipt::ApplyLog;
    use rune_update::windows::supervisor::publish_with_retry_for;
    use winreg::enums::{HKEY_CURRENT_USER, RegType};
    use winreg::{RegKey, RegValue};

    use super::BIN;
    use super::common::Folder;

    /// `edit_path` also sets a variable of the user, for a moment: one such test at a time.
    static ONE: Mutex<()> = Mutex::new(());

    /// A key that stands for `Environment`, removed when dropped.
    struct Scratch(
        String,
        RegKey,
        #[expect(dead_code, reason = "held until the key is removed")] MutexGuard<'static, ()>,
    );

    impl Scratch {
        #[expect(clippy::expect_used, reason = "a test helper fails the test")]
        fn new(name: &str) -> Self {
            let one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
            let path = format!(r"Software\MockawTest-{}-{name}", std::process::id());
            let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
                .create_subkey(&path)
                .expect("a key");
            Self(path, key, one)
        }

        #[expect(clippy::expect_used, reason = "a test helper fails the test")]
        fn set(&self, text: &str, vtype: RegType) {
            let units = text.encode_utf16().chain([0]);
            let bytes = Cow::Owned(units.flat_map(u16::to_le_bytes).collect());
            self.1
                .set_raw_value("Path", &RegValue { bytes, vtype })
                .expect("a value");
        }

        #[expect(clippy::expect_used, reason = "a test helper fails the test")]
        fn value(&self) -> (Vec<u8>, RegType) {
            let value = self.1.get_raw_value("Path").expect("a value");
            (value.bytes.into_owned(), value.vtype)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            drop(RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(&self.0));
        }
    }

    #[test]
    fn path_keeps_its_other_entries_byte_for_byte_and_its_type() {
        let key = Scratch::new("type");
        for vtype in [RegType::REG_EXPAND_SZ, RegType::REG_SZ] {
            key.set(r"%USERPROFILE%\tools;C:\b;", vtype.clone());
            let before = key.value();
            edit_path(&key.0, |path| add_entry(path, BIN)).expect("added");
            let (added, after) = key.value();
            assert_eq!(after, vtype);
            assert!(added.starts_with(&before.0[..before.0.len() - 2]));
            edit_path(&key.0, |path| remove_entry(path, BIN)).expect("taken out");
            assert_eq!(key.value(), before);
        }
        // Nothing of what told running programs is left behind.
        let own = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey("Environment")
            .expect("the user's variables");
        assert!(own.get_raw_value("MockawPathChanged").is_err());
    }

    #[test]
    fn a_path_is_made_where_there_is_none() {
        let key = Scratch::new("none");
        edit_path(&key.0, |path| add_entry(path, BIN)).expect("added");
        assert_eq!(key.value().1, RegType::REG_EXPAND_SZ);
    }

    #[test]
    fn a_path_that_is_not_a_text_is_left_as_it_is() {
        let key = Scratch::new("other");
        key.set(r"C:\a", RegType::REG_MULTI_SZ);
        let before = key.value();
        assert!(edit_path(&key.0, |path| add_entry(path, BIN)).is_err());
        assert_eq!(key.value(), before);
    }

    /// An install folder with an app and a command of these contents.
    #[expect(clippy::expect_used, reason = "a test helper fails the test")]
    fn install(root: &Path, app: &str, command: &Path) {
        fs::create_dir_all(root.join("bin")).expect("a folder");
        fs::write(root.join("mockaw-desktop.exe"), app).expect("an app");
        fs::copy(command, root.join(r"bin\mockaw.exe")).expect("a command");
    }

    /// What the helper of an update does, while a program of the install folder runs from it.
    #[test]
    fn an_update_is_placed_while_the_command_runs_from_the_install_folder() {
        let folder = Folder::new();
        let [root, staged, old] = ["App", "staged", "old"].map(|name| folder.0.join(name));
        let system = std::env::var_os("SystemRoot").expect("a Windows folder");
        let system = Path::new(&system).join("System32");
        // `cmd` waiting for its input stands for a running `mockaw start`.
        install(&root, "old", &system.join("cmd.exe"));
        install(&staged, "new", &system.join("whoami.exe"));
        let new = fs::read(staged.join(r"bin\mockaw.exe")).expect("the new command");
        let mut running = Command::new(root.join(r"bin\mockaw.exe"))
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .expect("a running command");
        let log = ApplyLog::new(&folder.0);
        let exe = Some("mockaw-desktop.exe");

        let placed = publish_with_retry_for(&root, &staged, &old, exe, None, &log);
        let still_runs = running.try_wait().expect("its state").is_none();
        running.kill().expect("stopped");
        running.wait().expect("ended");

        assert!(placed.is_ok(), "{:?}", placed.map(drop));
        assert!(still_runs);
        assert_eq!(fs::read(root.join(r"bin\mockaw.exe")).ok(), Some(new));
        assert_eq!(
            fs::read_to_string(root.join("mockaw-desktop.exe"))
                .ok()
                .as_deref(),
            Some("new")
        );
    }
}

/// The menu item of macOS, in a temporary folder that stands for `/usr/local/bin`.
#[cfg(unix)]
mod link {
    use std::fs;
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::path::{Path, PathBuf};
    use std::process::Command;

    use mockaw_desktop::terminal::{SCRIPT, bundled, install, must_move};
    use mockaw_desktop::update::Machine;

    use super::common::Folder;

    const ADDED: &str = "The mockaw command is installed. Open a new terminal to use it.";

    /// An app in `folder` with the command inside.
    #[expect(clippy::expect_used, reason = "a test helper fails the test")]
    fn app(folder: &Path) -> PathBuf {
        let command = folder.join("Mockaw.app/Contents/Helpers/mockaw");
        fs::create_dir_all(command.parent().expect("a folder")).expect("an app");
        fs::write(&command, "").expect("a command");
        command
    }

    #[expect(clippy::panic, reason = "a test helper fails the test")]
    fn never(_: &Path, _: &Path) -> Result<bool, String> {
        panic!("asked for a password")
    }

    #[test]
    fn the_command_is_linked_without_a_password_and_only_once() {
        let folder = Folder::new();
        let command = app(&folder.0);
        let link = folder.0.join("mockaw");

        assert_eq!(install(&command, &link, never), Ok(Some(ADDED.to_owned())));
        assert_eq!(fs::read_link(&link).ok().as_ref(), Some(&command));
        let again = install(&command, &link, never);
        assert_eq!(
            again,
            Ok(Some("The mockaw command is already installed.".to_owned()))
        );
    }

    #[test]
    fn a_link_to_another_mockaw_app_is_replaced() {
        let folder = Folder::new();
        let command = app(&folder.0.join("new"));
        let link = folder.0.join("mockaw");
        // The old app need not be there any more.
        symlink("/gone/Mockaw.app/Contents/Helpers/mockaw", &link).expect("a link");

        assert_eq!(install(&command, &link, never), Ok(Some(ADDED.to_owned())));
        assert_eq!(fs::read_link(&link).ok(), Some(command));
    }

    #[test]
    fn what_is_not_ours_is_never_replaced_and_is_named() {
        let folder = Folder::new();
        let command = app(&folder.0);
        let file = folder.0.join("file");
        fs::write(&file, "another tool").expect("a file");
        let directory = folder.0.join("directory");
        fs::create_dir(&directory).expect("a folder");
        let link = folder.0.join("link");
        symlink("../Cellar/mockaw-cli/1/bin/mockaw", &link).expect("a link");

        for (place, named) in [
            (&file, "file"),
            (&directory, "directory"),
            (&link, "Cellar"),
        ] {
            let refused = install(&command, place, never).expect_err("refused");
            assert!(refused.contains(named), "{refused}");
        }
        assert_eq!(
            fs::read_to_string(&file).ok().as_deref(),
            Some("another tool")
        );
        assert!(directory.is_dir());
        assert_eq!(
            fs::read_link(&link).ok(),
            Some(PathBuf::from("../Cellar/mockaw-cli/1/bin/mockaw"))
        );
    }

    #[test]
    fn a_password_is_asked_only_where_the_folder_is_missing_or_refuses() {
        let folder = Folder::new();
        let command = app(&folder.0);
        let missing = folder.0.join("bin/mockaw");
        let closed = folder.0.join("closed");
        fs::create_dir(&closed).expect("a folder");
        fs::set_permissions(&closed, fs::Permissions::from_mode(0o555)).expect("read only");

        for link in [missing, closed.join("mockaw")] {
            let mut asked = Vec::new();
            let done = install(&command, &link, |command, link| {
                asked.push((command.to_owned(), link.to_owned()));
                Ok(true)
            });
            assert_eq!(done, Ok(Some(ADDED.to_owned())));
            assert_eq!(asked, [(command.clone(), link.clone())]);
            // Cancelling the password is no error and says nothing.
            assert_eq!(install(&command, &link, |_, _| Ok(false)), Ok(None));
            let failed = install(&command, &link, |_, _| Err("no".to_owned()));
            assert!(failed.is_err_and(|words| words.contains("no")));
        }
        fs::set_permissions(&closed, fs::Permissions::from_mode(0o755)).expect("writable");
    }

    /// What runs with the administrator's rights checks the place once more.
    #[test]
    fn the_privileged_script_links_and_replaces_only_what_is_ours() {
        let folder = Folder::new();
        let command = app(&folder.0.join("it's \"here\" $HOME"));
        let link = folder.0.join("local bin/mockaw");
        let run = || {
            let arguments = [command.as_os_str(), link.as_os_str()];
            let mut sh = Command::new("/bin/sh");
            sh.args(["-c", SCRIPT, "sh"]).args(arguments);
            sh.status().expect("a shell").success()
        };

        assert!(run());
        assert_eq!(fs::read_link(&link).ok().as_ref(), Some(&command));
        assert!(run());
        fs::remove_file(&link).expect("removed");
        fs::write(&link, "another tool").expect("a file");
        assert!(!run());
        assert_eq!(
            fs::read_to_string(&link).ok().as_deref(),
            Some("another tool")
        );
        fs::remove_file(&link).expect("removed");
        symlink("/elsewhere/mockaw", &link).expect("a link");
        assert!(!run());
        assert_eq!(
            fs::read_link(&link).ok(),
            Some(PathBuf::from("/elsewhere/mockaw"))
        );
    }

    #[test]
    fn an_app_that_does_not_stay_has_to_be_moved_first() {
        let moved =
            "/private/var/folders/x/AppTranslocation/1/d/Mockaw.app/Contents/Helpers/mockaw";
        let image = "/Volumes/Mockaw/Mockaw.app/Contents/Helpers/mockaw";
        assert!(must_move(Path::new(moved), || false));
        assert!(must_move(Path::new(image), || true));
        // A disk that can be written, and a folder that cannot: the link works for both.
        assert!(!must_move(Path::new(image), || false));
        let applications = "/Applications/Mockaw.app/Contents/Helpers/mockaw";
        assert!(!must_move(Path::new(applications), || true));

        let translocated = install(Path::new(moved), Path::new("/nowhere/mockaw"), never);
        assert!(translocated.is_err_and(|words| words.starts_with("Move Mockaw to Applications")));
    }

    #[test]
    fn only_a_mac_app_that_homebrew_did_not_install_has_a_command_to_offer() {
        let folder = Folder::new();
        let command = app(&folder.0.join("Applications"));
        let exe = folder
            .0
            .join("Applications/Mockaw.app/Contents/MacOS/mockaw-desktop");
        let brew = folder.0.join("brew");
        let found = |os, exe: &Path| {
            bundled(Machine {
                os,
                exe,
                appimage: None,
                homebrew: &[&brew],
                installed_by_setup: false,
            })
        };

        assert_eq!(found("macos", &exe), Some(command));
        assert_eq!(found("linux", &exe), None);
        assert_eq!(found("windows", &exe), None);
        // Outside an app, and in one without the command.
        assert_eq!(
            found("macos", &folder.0.join("target/mockaw-desktop")),
            None
        );
        let empty = folder.0.join("Empty.app/Contents/MacOS/mockaw-desktop");
        assert_eq!(found("macos", &empty), None);
        fs::create_dir_all(brew.join("Caskroom/mockaw")).expect("a cask");
        assert_eq!(found("macos", &exe), None);
    }
}
