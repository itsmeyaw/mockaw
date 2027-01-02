//! Updates of the app itself (docs/adr/0005): how this copy was installed, and the work of checking
//! for, downloading and installing a new version with `rune-update`. Everything here blocks.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};
use std::{cmp, fs, thread};

use mockaw_core::{APP_ID, replace_file};
use rune::dirs::AppDirs;
use rune_update::apply::ApplyHostConfig;
use rune_update::config::UpdaterConfig;
use rune_update::engine::UpdateEngine;
use rune_update::feed::{
    CheckCtx, Feed, FeedOutcome, StaticJsonFeed, VersionPolicy, compare_semver,
};
use rune_update::model::{InstallKind, TargetArch, TargetOs, TargetPlatform, UpdateError};
use rune_update::platform::{Platform, PlatformBuilder};
use rune_update::store::{FileUpdateStore, MemoryUpdateStore, UpdateStore};
use rune_update::transport::UreqTransport;
use rune_update::trust::{SignatureMode, TrustPolicy};
use serde_json::{Value, json};

use crate::state::{Action, Install, Release, UpdateAction, UpdateEffect, UpdateFound};

/// Where new versions are offered for download.
pub const RELEASES: &str = "https://github.com/itsmeyaw/mockaw/releases/latest";
const FEED: &str = "https://github.com/itsmeyaw/mockaw/releases/latest/download/latest.json";
/// Where the files of an update are. The signature covers their bytes, not their address.
pub const DOWNLOADS: &str = "https://github.com/itsmeyaw/mockaw/releases/download/";
/// The most characters of release notes that are shown. The signature does not cover them.
const NOTES: usize = 4000;
const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Seconds between two checks the app makes by itself.
const DAY: u64 = 24 * 60 * 60;

/// The one target of each system that a release has (`scripts/update-feed.sh`).
const TARGET: &str = if cfg!(target_os = "macos") {
    "darwin-aarch64"
} else if cfg!(windows) {
    "windows-x64-zst"
} else {
    "linux-x64-appimage"
};

/// Where updates come from, and what they would replace.
#[derive(Clone, Debug)]
pub struct Source {
    /// The Ed25519 key that every update must be signed with.
    pub public_key: [u8; 32],
    pub feed: String,
    /// A download is taken only if its address starts with this.
    pub payloads: String,
    pub install: Install,
    /// The running program.
    pub exe: PathBuf,
    /// Where downloads are kept. `None` is `rune-update`'s own place.
    pub downloads: Option<PathBuf>,
}

/// The key in 64 hexadecimal digits.
fn key_in(hex: &str) -> Option<[u8; 32]> {
    let hex = hex.trim().as_bytes();
    if hex.len() != 64 || !hex.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    let mut key = [0; 32];
    for (byte, pair) in key.iter_mut().zip(hex.chunks(2)) {
        *byte = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    Some(key)
}

/// What [`install_of`] looks at.
#[derive(Clone, Copy, Debug)]
pub struct Machine<'a> {
    /// As [`std::env::consts::OS`] names it.
    pub os: &'a str,
    pub exe: &'a Path,
    /// The `AppImage` that is running, from the `APPIMAGE` variable.
    pub appimage: Option<&'a Path>,
    /// Where Homebrew may be.
    pub homebrew: &'a [&'a Path],
    /// Whether the Windows setup file installed this folder.
    pub installed_by_setup: bool,
}

fn writable(folder: &Path) -> bool {
    let probe = folder.join(format!(".mockaw-probe-{}", std::process::id()));
    let made = fs::File::create_new(&probe).is_ok();
    if made {
        drop(fs::remove_file(probe));
    }
    made
}

fn named(path: Option<&Path>, name: &str) -> bool {
    let last = path.and_then(Path::file_name).and_then(OsStr::to_str);
    last.is_some_and(|last| last.eq_ignore_ascii_case(name))
}

fn on_macos(machine: Machine<'_>) -> Install {
    let is_app = |path: &&Path| path.extension() == Some(OsStr::new("app"));
    let Some(app) = machine.exe.ancestors().find(is_app) else {
        return Install::Manual;
    };
    let has = |name: &str| app.components().any(|c| c.as_os_str() == name);
    // A cask moves the app to Applications and keeps a folder of its own.
    let cask = machine
        .homebrew
        .iter()
        .any(|prefix| prefix.join("Caskroom/mockaw").is_dir());
    if has("Caskroom") || (cask && named(app.parent(), "Applications")) {
        Install::Homebrew
    } else if has("AppTranslocation") || !app.parent().is_some_and(writable) {
        Install::Unwritable
    } else {
        Install::Itself
    }
}

/// Whether `exe` is in `…\apps\mockaw\<version>\`, where Scoop puts it.
fn in_scoop(exe: &Path) -> bool {
    let app = exe.parent().and_then(Path::parent);
    named(app, "mockaw") && named(app.and_then(Path::parent), "apps")
}

/// How this copy was installed, and so who may replace it.
pub fn install_of(machine: Machine<'_>) -> Install {
    match machine.os {
        "macos" => on_macos(machine),
        "windows" if machine.installed_by_setup => Install::Itself,
        "windows" if in_scoop(machine.exe) => Install::Scoop,
        "linux" => match machine.appimage {
            Some(file) if file.parent().is_some_and(writable) => Install::Itself,
            Some(_) => Install::Unwritable,
            None if machine.exe.starts_with("/usr/bin") => Install::Deb,
            None => Install::Manual,
        },
        _ => Install::Manual,
    }
}

#[cfg(windows)]
pub(crate) fn installed_by_setup(exe: &Path) -> bool {
    let product = crate::product::product();
    exe.parent()
        .is_some_and(|root| rune_update::win_install::receipt::installed_by_setup(&product, root))
}

#[cfg(not(windows))]
fn installed_by_setup(_: &Path) -> bool {
    false
}

/// Where Homebrew may be.
pub(crate) fn homebrew() -> [&'static Path; 2] {
    [Path::new("/opt/homebrew"), Path::new("/usr/local")]
}

/// The [`Source`] of the program at `exe`, or `None` if it was built without a public key. The key
/// comes from `MOCKAW_UPDATE_PUBLIC_KEY` at build time, which `build.rs` checks.
pub fn source_of(exe: PathBuf) -> Option<Source> {
    let public_key = key_in(option_env!("MOCKAW_UPDATE_PUBLIC_KEY")?)?;
    let appimage = std::env::var_os("APPIMAGE").map(PathBuf::from);
    let install = install_of(Machine {
        os: std::env::consts::OS,
        exe: &exe,
        appimage: appimage.as_deref(),
        homebrew: &homebrew(),
        installed_by_setup: installed_by_setup(&exe),
    });
    Some(Source {
        public_key,
        feed: FEED.to_owned(),
        payloads: DOWNLOADS.to_owned(),
        install,
        exe,
        downloads: None,
    })
}

fn config() -> UpdaterConfig {
    let mut config = UpdaterConfig::new("Mockaw", VERSION);
    APP_ID.clone_into(&mut config.bundle_id);
    // No version, system or anything else that could tell users apart.
    config.user_agent = Some("Mockaw".to_owned());
    config
}

#[cfg(target_os = "linux")]
fn linux(config: &UpdaterConfig) -> rune_update::linux::LinuxUpdateConfig {
    let mut linux = rune_update::linux::LinuxUpdateConfig::from_updater(config);
    "mockaw-desktop".clone_into(&mut linux.package_name);
    linux.appimage_inner_bin = Some(linux.package_name.clone());
    linux.deb_in_app = false;
    linux
}

/// Carries out the second half of an update and ends the process, if it was started for that.
/// Otherwise returns.
pub fn run_if_asked() {
    let data = || AppDirs::new(APP_ID).map(|dirs| dirs.data().to_path_buf());
    let host = ApplyHostConfig::new(data);
    #[cfg(target_os = "linux")]
    let host = host.with_linux(|| linux(&config()));
    #[cfg(windows)]
    let host = host.with_windows(|| rune_update::windows::supervisor::SupervisorConfig {
        product: Some(crate::product::product()),
        ..Default::default()
    });
    rune_update::apply::run_if_asked_with(host);
}

/// The last check the app made, so that it asks at most once a day and still knows the answer.
#[derive(Default)]
struct Last {
    checked: u64,
    newer: Option<Release>,
}

fn read_last(path: &Path) -> Last {
    let value: Value = fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    let text = |key| value.get(key).and_then(Value::as_str).map(str::to_owned);
    let newer = text("version").map(|version| Release {
        version,
        notes: text("notes"),
    });
    Last {
        checked: value.get("checked").and_then(Value::as_u64).unwrap_or(0),
        newer,
    }
}

fn is_newer(version: &str) -> bool {
    compare_semver(version, VERSION) == Some(cmp::Ordering::Greater)
}

fn reason(error: &dyn std::fmt::Display) -> String {
    format!("Cannot check for updates: {error}.")
}

fn refused(error: &dyn std::fmt::Display) -> String {
    format!("The update was not installed: {error}. Nothing was changed.")
}

/// Cuts notes that are too long to show.
fn clip(mut notes: String) -> String {
    if let Some((end, _)) = notes.char_indices().nth(NOTES) {
        notes.truncate(end);
        notes.push('…');
    }
    notes
}

/// The feed, refused if it names a download anywhere but under `from`.
struct Confined {
    feed: StaticJsonFeed,
    from: String,
}

impl Feed for Confined {
    fn id(&self) -> &str {
        self.feed.id()
    }

    fn check(&self, ctx: &CheckCtx<'_>) -> Result<FeedOutcome, UpdateError> {
        let outcome = self.feed.check(ctx)?;
        if let FeedOutcome::Available(found) = &outcome {
            let mut payloads = found.offer.payload.iter().chain(&found.fallback);
            let inside = |url: &String| url.starts_with(&self.from);
            if !payloads.all(|p| inside(&p.url) && p.deltas.iter().all(|d| inside(&d.url))) {
                return Err(UpdateError::verification(
                    "the feed names a download from outside this project's releases",
                ));
            }
        }
        Ok(outcome)
    }
}

/// The updates of the app, or nothing for a build that cannot check for them. A download ends when
/// this is dropped, with the app.
pub(crate) struct Updates(Option<Arc<Updater>>);

impl Updates {
    pub(crate) fn new(source: Option<Source>, folder: Option<PathBuf>) -> Self {
        Self(source.map(|source| Updater::new(source, folder)))
    }

    /// Answers through `deliver`.
    pub(crate) fn carry_out(
        &self,
        effect: UpdateEffect,
        deliver: &Arc<dyn Fn(Action) + Send + Sync>,
    ) {
        if let Some(updater) = &self.0 {
            let deliver = Arc::clone(deliver);
            updater.carry_out(effect, move |action| deliver(Action::AppUpdate(action)));
        }
    }
}

impl Drop for Updates {
    fn drop(&mut self) {
        if let Some(updater) = &self.0 {
            updater.cancel();
        }
    }
}

/// Does the work of [`UpdateEffect`]s, each on a thread of its own: a download must hold up neither
/// the files nor the end of the app.
struct Updater {
    source: Source,
    /// The app's own folder.
    folder: Option<PathBuf>,
    /// What downloads and installs, once the user asked for that.
    platform: Mutex<Option<Arc<dyn Platform>>>,
    cancelled: AtomicBool,
}

impl Updater {
    fn new(source: Source, folder: Option<PathBuf>) -> Arc<Self> {
        Arc::new(Self {
            source,
            folder,
            platform: Mutex::default(),
            cancelled: AtomicBool::new(false),
        })
    }

    fn carry_out(
        self: &Arc<Self>,
        effect: UpdateEffect,
        deliver: impl Fn(UpdateAction) + Send + 'static,
    ) {
        if effect == UpdateEffect::Cancel {
            return self.cancel();
        }
        if let UpdateEffect::Download(_) = effect {
            self.cancelled.store(false, Ordering::Release);
        }
        let updater = Arc::clone(self);
        thread::spawn(move || match effect {
            UpdateEffect::Check { manual } => {
                let found = updater.check(manual);
                deliver(UpdateAction::Checked { manual, found });
            }
            UpdateEffect::Download(attempt) => {
                let progress = |percent| deliver(UpdateAction::Progress(attempt, percent));
                let downloaded = updater.download(&progress);
                deliver(UpdateAction::Downloaded(attempt, downloaded));
            }
            UpdateEffect::HandOff => deliver(UpdateAction::HandedOff(updater.hand_off())),
            UpdateEffect::Restored => deliver(UpdateAction::Restored(updater.restored())),
            UpdateEffect::Cancel => {}
        });
    }

    fn platform(&self) -> Option<Arc<dyn Platform>> {
        let held = self.platform.lock();
        held.unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        if let Some(platform) = self.platform() {
            platform.cancel_in_flight();
        }
    }

    fn config(&self) -> UpdaterConfig {
        let mut config = config();
        config.updates_dir.clone_from(&self.source.downloads);
        config.trust = TrustPolicy {
            ed25519_public_keys: vec![self.source.public_key],
            signature_mode: SignatureMode::Required,
            // An old feed, though signed, is refused once a newer one was seen.
            enforce_monotonic_sequence: true,
            ..TrustPolicy::default()
        };
        config
    }

    fn feed(&self) -> Arc<dyn Feed> {
        let feed = StaticJsonFeed::new(&self.source.feed)
            .with_expected_identity("mockaw", "desktop", "stable")
            .with_preferred_targets(vec![TARGET.to_owned()])
            // Also refuses the feed format that does not say which app it is for.
            .with_require_rollout_percent(true)
            // So that an older version is told of, not taken for none.
            .with_version_policy(VersionPolicy::Different);
        Arc::new(Confined {
            feed,
            from: self.source.payloads.clone(),
        })
    }

    fn store(&self) -> Arc<dyn UpdateStore> {
        match &self.folder {
            Some(folder) => Arc::new(FileUpdateStore::new(folder.join("updater-store.json"))),
            None => Arc::new(MemoryUpdateStore::default()),
        }
    }

    /// What the feed offers now.
    fn offered(&self) -> Result<UpdateFound, String> {
        let engine = UpdateEngine::new(
            self.config(),
            self.feed(),
            Arc::new(UreqTransport::new()),
            self.store(),
        );
        let (Some(os), Some(arch)) = (TargetOs::current(), TargetArch::current()) else {
            return Ok(UpdateFound::NoDownload);
        };
        let install = match os {
            TargetOs::Macos => InstallKind::MacosApp,
            TargetOs::Windows => InstallKind::WindowsBundle,
            TargetOs::Linux => InstallKind::Linux(rune_update::model::LinuxPkgKind::AppImage),
        };
        let platform = TargetPlatform { os, arch, install };
        let outcome = engine.check_feed(platform, &[]);
        Ok(match outcome.map_err(|error| reason(&error))? {
            FeedOutcome::Available(found) => {
                let version = found.offer.version;
                match compare_semver(&version, VERSION) {
                    Some(cmp::Ordering::Greater) => UpdateFound::Newer(Release {
                        version,
                        notes: found.offer.notes.map(clip),
                    }),
                    Some(cmp::Ordering::Less) => UpdateFound::Older(version),
                    _ => UpdateFound::Current,
                }
            }
            FeedOutcome::NoTarget => UpdateFound::NoDownload,
            _ => UpdateFound::Current,
        })
    }

    /// Without `manual`, asks the server at most once a day, and never offers again by itself what
    /// did not start.
    fn check(&self, manual: bool) -> Result<UpdateFound, String> {
        let path = self.folder.as_ref().map(|f| f.join("update-check.json"));
        let mut last = path.as_deref().map_or_else(Last::default, read_last);
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        // A time in the future is a clock that was set back.
        let fresh = now.checked_sub(last.checked).is_some_and(|age| age < DAY);
        let found = if manual || !fresh {
            let found = self.offered();
            match &found {
                Ok(UpdateFound::Newer(release)) => last.newer = Some(release.clone()),
                Ok(_) => last.newer = None,
                Err(_) => {}
            }
            last.checked = now;
            if let (Some(folder), Some(path)) = (&self.folder, &path) {
                let newer = last.newer.as_ref();
                let text = json!({
                    "checked": last.checked,
                    "version": newer.map(|r| &r.version),
                    "notes": newer.and_then(|r| r.notes.as_ref()),
                })
                .to_string();
                // Without it the next start only asks again.
                drop(fs::create_dir_all(folder));
                drop(replace_file(path, text.as_bytes()));
            }
            found?
        } else {
            let newer = last.newer.filter(|release| is_newer(&release.version));
            newer.map_or(UpdateFound::Current, UpdateFound::Newer)
        };
        Ok(match found {
            UpdateFound::Newer(release) if !manual && self.did_not_start(&release.version) => {
                UpdateFound::Current
            }
            found => found,
        })
    }

    fn did_not_start(&self, version: &str) -> bool {
        // A store that cannot be read holds nothing back.
        let held = self.store().load();
        held.is_ok_and(|data| data.is_quarantined(version, None))
    }

    fn build(&self) -> Option<Arc<dyn Platform>> {
        let builder = PlatformBuilder::new(&self.source.exe, self.config()).feed(self.feed());
        #[cfg(target_os = "linux")]
        let builder = builder.linux(linux(&self.config()));
        #[cfg(windows)]
        let builder = builder.windows(rune_update::windows::WindowsOptions {
            product: Some(crate::product::product()),
            preferred_targets: vec![TARGET.to_owned()],
            ..Default::default()
        });
        builder.build()
    }

    /// Downloads the new version and checks it. Nothing of the installed app is touched.
    fn download(&self, progress: &dyn Fn(u8)) -> Result<Release, String> {
        let platform = self
            .build()
            .ok_or_else(|| "Mockaw cannot replace this copy of itself.".to_owned())?;
        let held = self.platform.lock();
        *held.unwrap_or_else(PoisonError::into_inner) = Some(Arc::clone(&platform));
        let target = platform.check().map_err(|error| refused(&error))?;
        let version = match target {
            Some(rune_update::machine::Target::Restart(version)) if is_newer(&version) => version,
            Some(rune_update::machine::Target::External { .. }) => {
                return Err(format!(
                    "Mockaw cannot replace itself here. Download it from {RELEASES}."
                ));
            }
            _ => return Err("This update is no longer offered. Check again.".to_owned()),
        };
        let shown = std::cell::Cell::new(None);
        let report = |_, done: u64, total: u64| {
            // Cancelled before there was anything to cancel.
            if self.cancelled.load(Ordering::Acquire) {
                platform.cancel_in_flight();
            }
            let percent = (done.min(total) * 100).checked_div(total);
            let percent = percent.and_then(|percent| u8::try_from(percent).ok());
            if let Some(percent) =
                percent.filter(|percent| shown.replace(Some(*percent)) != Some(*percent))
            {
                progress(percent);
            }
        };
        if self.cancelled.load(Ordering::Acquire) {
            return Err("Cancelled.".to_owned());
        }
        platform.stage(&report).map_err(|error| refused(&error))?;
        Ok(Release {
            version,
            notes: None,
        })
    }

    /// Starts the installer, which waits for the app to end.
    fn hand_off(&self) -> Result<bool, String> {
        let platform = self
            .platform()
            .ok_or_else(|| "Nothing was downloaded.".to_owned())?;
        platform.install().map_err(|error| refused(&error))?;
        Ok(platform.relaunches())
    }

    /// What to tell when the last update failed and the version before it is still installed.
    fn restored(&self) -> Option<String> {
        let platform = self.build()?;
        let failure = platform.peek_last_apply_failure()?;
        let saved = self.store().modify(&mut |data| {
            data.record_apply_failure(&failure.version, failure.digest.as_deref(), failure.kind);
            true
        });
        // Else it is told again, and remembered, at the next start.
        if saved.is_ok() {
            platform.clear_last_apply_failure();
        }
        Some(format!(
            "Mockaw {} could not be installed, so this version was put back: {}",
            failure.version, failure.message
        ))
    }
}
