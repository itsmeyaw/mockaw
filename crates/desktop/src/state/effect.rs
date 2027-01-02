//! What the state asks for. Each side that carries it out has a type of its own, which it matches
//! in full, so that an Effect that nobody carries out does not compile.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use mockaw_core::{Environment, Stamp};
use mockaw_server::{Options, Transactions};

use super::{Action, EnvironmentId, Job, Remembered, Settings, ThemeChoice, UpdateEffect};

/// Work to do outside the state.
#[derive(Debug)]
pub enum Effect {
    Window(WindowEffect),
    Background(BackgroundEffect),
}

/// What needs the window.
#[derive(Debug)]
pub enum WindowEffect {
    /// Puts text on the clipboard.
    Copy(String),
    /// Tells screen readers.
    Announce(String),
    /// Makes what the system draws follow the theme.
    Theme(ThemeChoice),
    /// Asks where to save the Environment that this specification, a path or a URL, describes.
    AskDestination(String),
    /// Everything is saved: end the app.
    Quit,
    /// The installer waits: end the app and start it again.
    Relaunch,
}

/// What blocks or needs tokio.
#[derive(Debug)]
pub enum BackgroundEffect {
    ReadList,
    Load(EnvironmentId, PathBuf),
    /// Sends the action after the delay.
    Later(Duration, Box<Action>),
    Server(EnvironmentId, ServerEffect),
    File(FileEffect),
    /// The user gave up its unsaved edits: what is queued to write them is not to be written.
    Abandon(EnvironmentId),
    /// Starts or stops watching the open files.
    Watching(bool),
    /// The Environment was closed: its file is no longer of interest.
    Forget(EnvironmentId, PathBuf),
    AppUpdate(UpdateEffect),
}

/// Work on the Mock Server of one Environment.
#[derive(Debug)]
pub enum ServerEffect {
    /// Starts it, stopping the one already running.
    Start {
        environment: Box<Environment>,
        options: Box<Options>,
        /// Where its Transactions are kept, across stops and starts.
        transactions: Arc<Transactions>,
    },
    /// Serves the edited Environment from the running one.
    Update {
        environment: Box<Environment>,
        disabled_routes: Vec<String>,
    },
    Stop,
}

/// Work on files, done one at a time and in the order asked.
#[derive(Debug)]
pub enum FileEffect {
    SaveList(Box<Remembered>),
    SaveSettings(Box<Settings>),
    /// Writes the Environment File. A file found changed by another program is not written over,
    /// unless the user chose to `replace` whatever is there.
    Write {
        id: EnvironmentId,
        path: PathBuf,
        environment: Box<Environment>,
        revision: u64,
        replace: bool,
    },
    /// Writes a file that a recorded Route answers with.
    WriteFile(PathBuf, Vec<u8>),
    /// Looks at an Environment File and reports [`OnDisk`](super::OnDisk).
    Check(EnvironmentId, PathBuf),
    /// From now on this is what the file is expected to hold.
    Known(PathBuf, Stamp),
    /// One that can take long is not waited for by the others.
    Job(Job),
}

impl From<WindowEffect> for Effect {
    fn from(effect: WindowEffect) -> Self {
        Self::Window(effect)
    }
}

impl From<BackgroundEffect> for Effect {
    fn from(effect: BackgroundEffect) -> Self {
        Self::Background(effect)
    }
}

impl From<FileEffect> for Effect {
    fn from(effect: FileEffect) -> Self {
        BackgroundEffect::File(effect).into()
    }
}
