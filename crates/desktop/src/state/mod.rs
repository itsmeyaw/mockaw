//! What the app knows: the open Environments, the selection, the state of their Mock Servers and
//! the messages for the user. No UI here: an [`Action`] goes in and the [`Effect`]s that have to be
//! carried out come back.

mod change;
mod curl;
mod disk;
mod document;
mod edit;
mod effect;
mod environment;
mod imports;
mod library;
mod logs;
mod parts;
mod preferences;
mod recorded;
mod save;
mod server;
mod sockets;
mod status;
mod told;
mod update;

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::mem;
use std::path::PathBuf;
use std::time::Duration;

use mockaw_core::{Environment, Opened, Removed};

pub use disk::{Disk, DiskAction, OnDisk};
pub use document::{Document, Row, RowItem};
pub use edit::{Edit, HeaderChange, HeaderList, ResponseField, RouteField, Setting, clean_path};
pub use effect::{BackgroundEffect, Effect, FileEffect, ServerEffect, WindowEffect};
pub use environment::{Content, OpenEnvironment, Server, View};
pub use imports::ImportStep;
pub use library::{
    Addition, Candidate, Found, Job, LibraryAction, Note, Offer, Reimporting, Report,
};
pub use logs::{Entry, HarExport, LogRow, Logs, LogsAction, Notice, local_time};
pub use parts::{BucketChange, CallbackChange, RuleChange, SendChange, TlsChange};
pub use preferences::{Settings, ThemeChoice, WatchMode};
pub use recorded::after_prefix;
pub use save::{Problem, Save, SaveAction};
pub use server::ServerAction;
pub use sockets::{SocketEntry, SocketEvent};
pub use status::{Control, Press, Status};
pub use told::{Told, method_label};
pub use update::{Install, Release, Step, Update, UpdateAction, UpdateEffect, UpdateFound};

/// How many server problems one Environment lists at a time: the newest.
pub const MAX_PROBLEMS: usize = 20;

/// How long after the last edit a file is written, as Mockoon waits.
const SAVE_DELAY: Duration = Duration::from_secs(1);
/// How long a deletion waits for its second press, as in Mockoon.
const CONFIRM_TIME: Duration = Duration::from_secs(4);
/// How long a deletion can be undone from its notice, as in Mockoon.
const UNDO_TIME: Duration = Duration::from_secs(8);
/// How long good news stays on screen, as in Mockoon.
const NOTE_TIME: Duration = Duration::from_secs(5);
/// How long a button that copies says so.
const COPIED_TIME: Duration = Duration::from_secs(3);
/// A restart that takes this long is said to be one. Requests are refused while it lasts.
const SLOW_RESTART: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EnvironmentId(u64);

/// The widths of the two list columns in points, so that they stay as the window is resized.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Columns {
    pub environments: f32,
    /// Of the list in the panel, which is the same one for Routes, Logs and Setup.
    pub list: f32,
}

impl Columns {
    /// The least and the most of each, in the order of the fields.
    pub const ENVIRONMENTS: (f32, f32) = (232.0, 360.0);
    pub const LIST: (f32, f32) = (200.0, 360.0);

    fn within_limits(self) -> Self {
        let within = |width: f32, (least, most): (f32, f32)| width.clamp(least, most);
        Self {
            environments: within(self.environments, Self::ENVIRONMENTS),
            list: within(self.list, Self::LIST),
        }
    }
}

impl Default for Columns {
    fn default() -> Self {
        Self {
            environments: 264.0,
            list: 248.0,
        }
    }
}

/// What the app's own file remembers between runs. What belongs to one Environment is kept by its
/// file, as two files may hold the same UUID.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Remembered {
    /// The open Environment Files, in order.
    pub paths: Vec<PathBuf>,
    /// UUIDs of switched off Routes, by Environment File.
    pub disabled_routes: BTreeMap<PathBuf, Vec<String>>,
    /// UUIDs of closed Folders, by Environment File.
    pub collapsed_folders: BTreeMap<PathBuf, Vec<String>>,
    /// The file of the selected Environment.
    pub selected: Option<PathBuf>,
    pub view: View,
    /// UUIDs of the Routes that have a tab, by Environment File.
    pub open_routes: BTreeMap<PathBuf, Vec<String>>,
    /// UUID of the Route that is shown, by Environment File. Where there is none it is the overview.
    pub selected_routes: BTreeMap<PathBuf, String>,
    pub columns: Columns,
}

/// Something deleted that can still be put back.
#[derive(Debug)]
pub struct Undo {
    pub id: EnvironmentId,
    /// What was deleted, for the user.
    pub words: String,
    /// UUID of the deleted Route, which is shown again once it is back.
    route: Option<String>,
    /// What the deletion did to the things that used it.
    pub note: Option<String>,
    /// Counts the deletions, to tell one from the next.
    pub number: u64,
    removed: Removed,
}

/// What an [`Edit`] changes: what is selected.
#[derive(Debug, PartialEq, Eq)]
pub struct Selection {
    environment: Option<EnvironmentId>,
    view: View,
    route: Option<String>,
    response: Option<String>,
    callback: Option<String>,
}

/// More Environments than this are listed with the stopped ones apart.
pub const FEW: usize = 8;

/// What the menu of an Environment changes about the list, or takes from it.
#[derive(Clone, Copy, Debug)]
pub enum Listed {
    /// To the place of the one that is listed below or above it.
    Move {
        down: bool,
    },
    CopyAddress,
}

/// What goes away, as the user wants it to or as its time is over.
#[derive(Clone, Copy, Debug)]
pub enum Dismiss {
    Undo,
    Repairs(EnvironmentId),
    LeftOut(EnvironmentId),
    Problems(EnvironmentId),
    Messages,
    /// The second press did not come in time.
    ArmedOver(u64),
    /// The time to say that something was copied is over, for the copy with this number.
    CopiedOver(u64),
    /// The time to undo this deletion is over.
    UndoOver(u64),
    /// The time of this note is over.
    NoteOver(u64),
}

/// Something the user did, or that the background reports.
#[derive(Debug)]
pub enum Action {
    /// The app started, asked to open these files.
    Launch(Vec<PathBuf>),
    /// Start the Mock Servers of these files once they are read.
    StartWhenLoaded(Vec<PathBuf>),
    Open(Vec<PathBuf>),
    /// Makes a new Environment in this file.
    Create(PathBuf),
    /// Reads a file again that could not be opened.
    Retry(EnvironmentId),
    Select(EnvironmentId),
    /// Shows a view: of Routes the overview of them all.
    Show(View),
    /// Shows a Route in its tab, which it gets if it has none.
    SelectRoute(String),
    /// Closes the tab of a Route.
    CloseRoute(String),
    /// Closes the tabs of all Routes of the selected Environment.
    CloseRoutes,
    SelectResponse(String),
    SelectBucket(String),
    SelectCallback(String),
    ToggleFolder(String),
    /// Shows only the Routes that match.
    Filter(String),
    /// Changes the selected Environment.
    Edit(Edit),
    /// Copies the selected Route into this other Environment and goes there.
    CopyRoute(EnvironmentId),
    Logs(LogsAction),
    Undo,
    /// The first press of something that asks twice, named by a key of the view's choice.
    Arm(String),
    /// Puts `text` on the clipboard, which the button that is for `from` then says.
    Copy {
        from: String,
        text: String,
    },
    /// What became of an Environment File that another program may have changed.
    Disk(EnvironmentId, DiskAction),
    /// The user changed a setting of the app.
    Prefer(Box<Settings>),
    Library(LibraryAction),
    Resize(Columns),
    /// Something done to an Environment of the list.
    Listed(EnvironmentId, Listed),
    /// The columns have not been resized for a moment since the resize with this number.
    LayoutDue(u64),
    Dismiss(Dismiss),
    Save(SaveAction),
    Server(ServerAction),
    AppUpdate(UpdateAction),
    /// What was remembered from the last run. Without `writable` it must not be saved over.
    ListRead {
        remembered: Remembered,
        problem: Option<String>,
        writable: bool,
    },
    Loaded(EnvironmentId, Result<Box<Opened>, String>),
    ServerProblem(EnvironmentId, String),
    /// Something that concerns no Environment went wrong.
    Failed(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum List {
    /// Not read yet, so saving now would lose it.
    #[default]
    Unread,
    Writable,
    ReadOnly,
}

#[derive(Debug, Default)]
pub struct Workspace {
    pub environments: Vec<OpenEnvironment>,
    pub selected: Option<EnvironmentId>,
    pub view: View,
    /// Problems that belong to no Environment.
    pub messages: Vec<String>,
    pub undo: Option<Undo>,
    pub settings: Settings,
    /// Where the app keeps its own files.
    pub app_folder: Option<PathBuf>,
    /// The `mockaw` command inside the app, which the user can install. `None` where there is
    /// none to install.
    pub app_command: Option<PathBuf>,
    /// The token of the Admin API for as long as the app runs.
    pub admin_token: Option<String>,
    pub note: Option<Note>,
    /// The question whether to copy Mockoon's Environments, while it is asked.
    pub offer: Option<Offer>,
    pub reimport: Option<Reimporting>,
    reimports: u64,
    imports: imports::Imports,
    pub columns: Columns,
    pub update: Update,
    resizes: u64,
    searches: u64,
    /// Environments whose files changed while they were being read.
    recheck: HashSet<EnvironmentId>,
    notes: u64,
    /// The key of what was pressed once and asks for a second press, and which press that was.
    armed: Option<(String, u64)>,
    arms: u64,
    /// What was copied a moment ago, and which copy that was.
    copied: Option<(String, u64)>,
    copies: u64,
    /// The user asked to quit, and the app waits for the files to be written.
    pub quitting: bool,
    list: List,
    remembered: Remembered,
    /// Files asked for at launch, opened after the ones in the list.
    requested: Vec<PathBuf>,
    /// Files whose Mock Servers start once they are read.
    start_when_loaded: Vec<PathBuf>,
    next_id: u64,
    deletions: u64,
    /// The Environments that stay listed as the stopped ones while the list is in use.
    held: Option<HashSet<EnvironmentId>>,
}

/// A name for a new Environment from the name of its file, as Mockoon makes one.
fn name_of(path: &std::path::Path) -> String {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let words = stem.replace(['_', '-'], " ");
    let mut letters = words.chars();
    letters.next().map_or_else(
        || "New environment".to_owned(),
        |first| first.to_uppercase().chain(letters).collect(),
    )
}

/// What is remembered of an Environment: its open Routes and the one that is shown, its closed
/// Folders and its switched off Routes.
type Kept = (
    Vec<String>,
    Option<String>,
    BTreeSet<String>,
    BTreeSet<String>,
);

fn kept(document: &Document) -> Kept {
    (
        document.open.clone(),
        document.route.clone(),
        document.collapsed.clone(),
        document.disabled.clone(),
    )
}

impl Workspace {
    pub fn environment(&self, id: EnvironmentId) -> Option<&OpenEnvironment> {
        self.environments.iter().find(|e| e.id == id)
    }

    pub fn selected_environment(&self) -> Option<&OpenEnvironment> {
        self.environment(self.selected?)
    }

    /// The Environments as they are listed: in their own order, but of more than [`FEW`] those with
    /// a stopped Mock Server are apart, after all others.
    pub fn listed(&self) -> (Vec<&OpenEnvironment>, Vec<&OpenEnvironment>) {
        let many = self.environments.len() > FEW;
        let first = |e: &&OpenEnvironment| match &self.held {
            Some(stopped) => !stopped.contains(&e.id),
            None => !(many && e.is_stopped()),
        };
        self.environments.iter().partition(first)
    }

    /// While the list is in use, no row changes its group: the next press would hit another one.
    pub fn hold_list(&mut self, in_use: bool) {
        if !in_use {
            self.held = None;
        } else if self.held.is_none() {
            self.held = Some(self.listed().1.iter().map(|e| e.id).collect());
        }
    }

    /// The Environment listed after this one, or before it, which it changes places with.
    pub fn beside(&self, id: EnvironmentId, down: bool) -> Option<EnvironmentId> {
        let (first, stopped) = self.listed();
        [first, stopped].iter().find_map(|group| {
            let at = group.iter().position(|e| e.id == id)?;
            let to = if down { at + 1 } else { at.checked_sub(1)? };
            group.get(to).map(|e| e.id)
        })
    }

    /// The selected Environment, if its file has been read.
    pub fn document(&self) -> Option<&Document> {
        self.selected_environment()?.document()
    }

    fn environment_mut(&mut self, id: EnvironmentId) -> Option<&mut OpenEnvironment> {
        self.environments.iter_mut().find(|e| e.id == id)
    }

    /// Whether `key` was pressed once and waits for the second press.
    pub fn armed(&self, key: &str) -> bool {
        self.armed.as_ref().is_some_and(|(armed, _)| armed == key)
    }

    fn arm(&mut self, key: String) -> Vec<Effect> {
        self.arms += 1;
        self.armed = Some((key, self.arms));
        let disarm = Box::new(Action::Dismiss(Dismiss::ArmedOver(self.arms)));
        vec![BackgroundEffect::Later(CONFIRM_TIME, disarm).into()]
    }

    /// Whether the text that is for `from` was copied a moment ago.
    pub fn copied(&self, from: &str) -> bool {
        self.copied
            .as_ref()
            .is_some_and(|(copied, _)| copied == from)
    }

    fn copy(&mut self, from: String, text: String) -> Vec<Effect> {
        self.copies += 1;
        self.copied = Some((from, self.copies));
        let over = Box::new(Action::Dismiss(Dismiss::CopiedOver(self.copies)));
        vec![
            WindowEffect::Copy(text).into(),
            WindowEffect::Announce("Copied".to_owned()).into(),
            BackgroundEffect::Later(COPIED_TIME, over).into(),
        ]
    }

    /// What the user does next takes back a first press.
    fn disarm_for(&mut self, action: &Action) {
        if matches!(
            action,
            Action::Edit(_)
                | Action::Select(_)
                | Action::Disk(..)
                | Action::Save(SaveAction::Discard(_))
        ) && !matches!(action, Action::Disk(_, DiskAction::Found(_)))
        {
            self.armed = None;
        }
    }

    pub fn apply(&mut self, action: Action) -> Vec<Effect> {
        let before = (self.selected, self.view);
        let effects = self.carry_out(action);
        let view = self.view;
        if let Some(entry) = self.selected.and_then(|id| self.environment_mut(id)) {
            entry.view = view;
            if view.is_setup() {
                entry.setup = view;
            }
        }
        for entry in &mut self.environments {
            entry.check_restart(&self.settings);
        }
        // Only the Logs in sight are listed.
        if (self.selected, self.view) != before {
            self.refresh_logs();
        }
        effects
    }

    /// Goes to an Environment, where what was shown of it last is shown again.
    fn select(&mut self, id: Option<EnvironmentId>) {
        if self.selected == id {
            return;
        }
        self.selected = id;
        if let Some(entry) = self.selected_environment() {
            self.view = entry.view;
        }
    }

    pub fn selection(&self) -> Selection {
        let document = self.document();
        Selection {
            environment: self.selected,
            view: self.view,
            route: document.and_then(|d| d.route.clone()),
            response: document.and_then(|d| d.response.clone()),
            callback: document.and_then(|d| d.callback.clone()),
        }
    }

    fn carry_out(&mut self, action: Action) -> Vec<Effect> {
        self.disarm_for(&action);
        match action {
            Action::Arm(key) => self.arm(key),
            Action::Copy { from, text } => self.copy(from, text),
            Action::Launch(paths) => self.launch(paths),
            Action::StartWhenLoaded(paths) => self.start_when_loaded(paths),
            Action::ListRead {
                remembered,
                problem,
                writable,
            } => self.list_read(remembered, problem, writable),
            Action::Open(paths) => self.open(paths),
            Action::Create(path) => self.create(path),
            Action::Retry(id) => self.retry(id),
            Action::Loaded(id, result) => self.loaded(id, result),
            Action::Select(id) => self.navigate(|workspace| workspace.select_open(id)),
            Action::Show(view) => self.navigate(|workspace| workspace.show(view)),
            Action::SelectRoute(uuid) => self.go_to(View::Routes, |d| d.select_route(&uuid)),
            Action::SelectBucket(uuid) => self.go_to(View::Data, |d| d.bucket = Some(uuid)),
            Action::SelectCallback(uuid) => {
                self.go_to(View::Callbacks, |d| d.callback = Some(uuid))
            }
            Action::CloseRoute(uuid) => self.go_to(self.view, |d| d.close_route(&uuid)),
            Action::CloseRoutes => self.go_to(self.view, Document::close_routes),
            Action::SelectResponse(uuid) => self.go_to(self.view, |d| d.response = Some(uuid)),
            Action::Filter(filter) => self.go_to(self.view, |d| d.set_filter(filter)),
            Action::ToggleFolder(uuid) => self.go_to(self.view, |d| d.toggle_folder(&uuid)),
            Action::Edit(edit) => self.edit(edit),
            Action::CopyRoute(to) => self.copy_route(to),
            Action::Logs(action) => self.logs(action),
            Action::Undo => self.undo(),
            Action::Server(action) => self.server(action),
            Action::Save(action) => self.save(action),
            Action::Disk(id, action) => self.disk(id, action),
            Action::Prefer(settings) => self.prefer(*settings),
            Action::Library(action) => self.library(action),
            Action::Resize(columns) => self.resize(columns),
            Action::LayoutDue(number) => self.layout_due(number),
            Action::Listed(id, Listed::Move { down }) => self.move_environment(id, down),
            Action::Listed(id, Listed::CopyAddress) => self.copy_address(id),
            Action::AppUpdate(action) => self.update(action),
            Action::Dismiss(what) => self.dismiss(what),
            Action::ServerProblem(id, problem) => self.server_problem(id, problem),
            Action::Failed(message) => self.failed(message),
        }
    }

    fn selected_mut(&mut self) -> Option<&mut Document> {
        let id = self.selected?;
        self.environment_mut(id)?.document_mut()
    }

    /// What the app was started with. The list is read first, and the files asked for are opened
    /// after what it names.
    fn launch(&mut self, paths: Vec<PathBuf>) -> Vec<Effect> {
        self.requested = paths;
        vec![BackgroundEffect::ReadList.into()]
    }

    fn start_when_loaded(&mut self, paths: Vec<PathBuf>) -> Vec<Effect> {
        self.start_when_loaded = paths;
        Vec::new()
    }

    fn move_environment(&mut self, id: EnvironmentId, down: bool) -> Vec<Effect> {
        let position = |id| self.environments.iter().position(|e| e.id == id);
        let to = self.beside(id, down).and_then(position);
        let Some((from, to)) = position(id).zip(to) else {
            return Vec::new();
        };
        let moved = self.environments.remove(from);
        self.environments.insert(to, moved);
        self.remember()
    }

    fn copy_address(&mut self, id: EnvironmentId) -> Vec<Effect> {
        let Some(address) = self.environment(id).and_then(OpenEnvironment::address) else {
            return Vec::new();
        };
        let mut effects = vec![WindowEffect::Copy(address.clone()).into()];
        effects.extend(self.tell(format!("Copied {address}")));
        effects
    }

    fn resize(&mut self, columns: Columns) -> Vec<Effect> {
        let columns = columns.within_limits();
        if self.columns == columns {
            return Vec::new();
        }
        self.columns = columns;
        self.resizes += 1;
        let due = Box::new(Action::LayoutDue(self.resizes));
        vec![BackgroundEffect::Later(SAVE_DELAY, due).into()]
    }

    fn layout_due(&mut self, number: u64) -> Vec<Effect> {
        if number != self.resizes {
            return Vec::new();
        }
        self.remember()
    }

    /// Shows something else, which is remembered for the next start.
    fn navigate(&mut self, go: impl FnOnce(&mut Self)) -> Vec<Effect> {
        let id = self.selected;
        let before = self.shown(id);
        go(self);
        if self.shown(id) == before {
            return Vec::new();
        }
        self.remember()
    }

    /// Goes to `view` and to what `pick` selects there, if the selected Environment is read.
    fn go_to(&mut self, view: View, pick: impl FnOnce(&mut Document)) -> Vec<Effect> {
        self.navigate(|workspace| {
            if let Some(document) = workspace.selected_mut() {
                pick(document);
                workspace.view = view;
            }
        })
    }

    /// Goes to an Environment, unless it is not open any more.
    fn select_open(&mut self, id: EnvironmentId) {
        if self.environment(id).is_some() {
            self.select(Some(id));
        }
    }

    fn show(&mut self, view: View) {
        self.view = view;
        if view == View::Routes
            && let Some(document) = self.selected_mut()
        {
            document.show(None);
        }
    }

    /// What is selected and how `id` is shown, as far as it is remembered.
    fn shown(&self, id: Option<EnvironmentId>) -> (Option<EnvironmentId>, View, Option<Kept>) {
        let document = id.and_then(|id| self.environment(id)?.document());
        (self.selected, self.view, document.map(kept))
    }

    fn dismiss(&mut self, what: Dismiss) -> Vec<Effect> {
        match what {
            Dismiss::Undo => self.undo = None,
            Dismiss::Repairs(id) => {
                if let Some(entry) = self.environment_mut(id) {
                    entry.repairs.clear();
                }
            }
            Dismiss::LeftOut(id) => self.set_left_out(id, Vec::new()),
            Dismiss::Problems(id) => {
                if let Some(entry) = self.environment_mut(id) {
                    entry.problems.clear();
                }
            }
            Dismiss::Messages => self.messages.clear(),
            Dismiss::ArmedOver(press) => {
                self.armed = self.armed.take().filter(|(_, armed)| *armed != press);
            }
            Dismiss::CopiedOver(number) => {
                self.copied = self.copied.take().filter(|(_, copy)| *copy != number);
            }
            Dismiss::UndoOver(number) => {
                self.undo = self.undo.take().filter(|undo| undo.number != number);
            }
            Dismiss::NoteOver(number) => {
                self.note = self.note.take().filter(|note| note.number != number);
            }
        }
        Vec::new()
    }

    fn server_problem(&mut self, id: EnvironmentId, problem: String) -> Vec<Effect> {
        if let Some(entry) = self.environment_mut(id) {
            entry.add_problem(problem);
        }
        Vec::new()
    }

    fn failed(&mut self, message: String) -> Vec<Effect> {
        self.messages.push(message);
        Vec::new()
    }

    /// Adds `path` at `position` unless it is open already. Returns its id and whether it is new.
    fn add(&mut self, position: usize, path: PathBuf) -> (EnvironmentId, bool) {
        if let Some(open) = self.environments.iter().find(|e| e.path == path) {
            return (open.id, false);
        }
        self.next_id += 1;
        let id = EnvironmentId(self.next_id);
        let entry = OpenEnvironment::new(id, path);
        self.environments.insert(position, entry);
        (id, true)
    }

    /// Writes the remembered list, after taking in what the open Environments changed.
    fn remember(&mut self) -> Vec<Effect> {
        for entry in &self.environments {
            let Some(document) = entry.document() else {
                continue;
            };
            let lists = [
                (&mut self.remembered.disabled_routes, &document.disabled),
                (&mut self.remembered.collapsed_folders, &document.collapsed),
            ];
            for (remembered, current) in lists {
                if current.is_empty() {
                    remembered.remove(&entry.path);
                } else {
                    let current = current.iter().cloned().collect();
                    remembered.insert(entry.path.clone(), current);
                }
            }
            let open = &mut self.remembered.open_routes;
            if document.open.is_empty() {
                open.remove(&entry.path);
            } else {
                open.insert(entry.path.clone(), document.open.clone());
            }
            let selected = &mut self.remembered.selected_routes;
            match &document.route {
                Some(route) => selected.insert(entry.path.clone(), route.clone()),
                None => selected.remove(&entry.path),
            };
        }
        self.remembered.paths = self.environments.iter().map(|e| e.path.clone()).collect();
        self.remembered.selected = self.selected_environment().map(|e| e.path.clone());
        self.remembered.view = self.view;
        self.remembered.columns = self.columns;
        let save = FileEffect::SaveList(Box::new(self.remembered.clone())).into();
        (self.list == List::Writable)
            .then_some(save)
            .into_iter()
            .collect()
    }

    fn open(&mut self, paths: Vec<PathBuf>) -> Vec<Effect> {
        let mut effects = Vec::new();
        let mut first = None;
        let before = self.environments.len();
        let selected = self.selected;
        for path in paths {
            let (id, new) = self.add(self.environments.len(), path.clone());
            first.get_or_insert(id);
            // Asking for a file that could not be opened reads it again.
            if new {
                if let Some(entry) = self.environment_mut(id) {
                    entry.before = selected;
                }
                effects.push(BackgroundEffect::Load(id, path).into());
            } else {
                effects.extend(self.retry(id));
            }
        }
        self.select(first.or(self.selected));
        if self.environments.len() > before || self.selected != selected {
            effects.extend(self.remember());
        }
        effects
    }

    fn create(&mut self, path: PathBuf) -> Vec<Effect> {
        if self.environments.iter().any(|e| e.path == path) {
            let message = format!("{} is already open.", path.display());
            self.messages.push(message);
            return Vec::new();
        }
        let mut environment = Environment::starter(name_of(&path));
        environment.port = self.free_port();
        self.add_new(self.environments.len(), path, environment)
    }

    /// The port after the selected Environment's that no open one uses, or 3000.
    fn free_port(&self) -> u16 {
        let used: Vec<u16> = self
            .environments
            .iter()
            .filter_map(|e| Some(e.document()?.environment.port))
            .collect();
        let after = self.document().map(|d| d.environment.port.wrapping_add(1));
        let first = after.unwrap_or(3000).max(1);
        (first..=u16::MAX)
            .find(|port| !used.contains(port))
            .unwrap_or(first)
    }

    fn list_read(
        &mut self,
        remembered: Remembered,
        problem: Option<String>,
        writable: bool,
    ) -> Vec<Effect> {
        self.messages.extend(problem);
        let mut effects = Vec::new();
        // In front of anything opened while the list was still being read.
        let mut position = 0;
        for path in &remembered.paths {
            let (id, new) = self.add(position, path.clone());
            if new {
                position += 1;
                effects.push(BackgroundEffect::Load(id, path.clone()).into());
            }
        }
        let listed = remembered.paths.clone();
        let selected = remembered.selected.clone();
        self.view = remembered.view;
        self.columns = remembered.columns;
        self.remembered = remembered;
        self.list = if writable {
            List::Writable
        } else {
            List::ReadOnly
        };
        // Before the files asked for are opened, so that they know what was selected.
        self.selected = self.selected.or_else(|| {
            let last = self
                .environments
                .iter()
                .find(|e| Some(&e.path) == selected.as_ref());
            last.or(self.environments.first()).map(|e| e.id)
        });
        let requested = mem::take(&mut self.requested);
        effects.extend(self.open(requested));
        self.selected = self.selected.or(self.environments.first().map(|e| e.id));
        // `open` saves if it added a file; this covers files opened before the list arrived.
        let saved = effects.iter().any(|e| {
            matches!(
                e,
                Effect::Background(BackgroundEffect::File(FileEffect::SaveList(_)))
            )
        });
        if !saved && self.environments.iter().map(|e| &e.path).ne(&listed) {
            effects.extend(self.remember());
        }
        effects.extend(self.first_start(listed.is_empty()));
        if self.settings.theme != ThemeChoice::System {
            effects.push(WindowEffect::Theme(self.settings.theme).into());
        }
        effects
    }

    /// At the first start, looks for Mockoon's Environments to offer a copy of them.
    fn first_start(&mut self, nothing_listed: bool) -> Vec<Effect> {
        if !nothing_listed || self.settings.mockoon_offered {
            return Vec::new();
        }
        self.settings.mockoon_offered = true;
        let save = FileEffect::SaveSettings(Box::new(self.settings.clone())).into();
        vec![save, self.find_mockoon(None, false)]
    }

    fn retry(&mut self, id: EnvironmentId) -> Vec<Effect> {
        let Some(entry) = self.environment_mut(id) else {
            return Vec::new();
        };
        if !matches!(entry.content, Content::Failed(_)) {
            return Vec::new();
        }
        entry.content = Content::Loading;
        vec![BackgroundEffect::Load(id, entry.path.clone()).into()]
    }

    /// Takes an Environment off the list and stops its Mock Server.
    fn remove(&mut self, id: EnvironmentId) -> Vec<Effect> {
        let Some(position) = self.environments.iter().position(|e| e.id == id) else {
            return Vec::new();
        };
        let closed = self.environments.remove(position);
        let mut effects = Vec::new();
        if !matches!(closed.server, Server::Stopped | Server::Failed(_)) {
            effects.push(BackgroundEffect::Server(id, ServerEffect::Stop).into());
        }
        if self.selected == Some(id) {
            let neighbour = self.environments.get(position);
            let next = neighbour.or(self.environments.last()).map(|e| e.id);
            self.select(next);
        }
        self.undo = self.undo.take().filter(|u| u.id != id);
        effects.push(BackgroundEffect::Forget(id, closed.path).into());
        effects.extend(self.remember());
        effects
    }

    fn loaded(&mut self, id: EnvironmentId, result: Result<Box<Opened>, String>) -> Vec<Effect> {
        let Some(position) = self.environments.iter().position(|e| e.id == id) else {
            return Vec::new();
        };
        let entry = &mut self.environments[position];
        match result {
            Ok(mut opened) => {
                entry.repairs = told::repairs(&mut opened);
                let mut document = Document::new(*opened);
                if let Some(disabled) = self.remembered.disabled_routes.get(&entry.path) {
                    document.disabled = disabled.iter().cloned().collect();
                }
                if let Some(collapsed) = self.remembered.collapsed_folders.get(&entry.path) {
                    document.collapsed = collapsed.iter().cloned().collect();
                    document.list();
                }
                // Versions without tabs remembered only the one shown, which gets its tab here.
                let open = self.remembered.open_routes.get(&entry.path);
                let shown = self.remembered.selected_routes.get(&entry.path);
                document.restore_tabs(open.map_or(&[], Vec::as_slice), shown);
                entry.content = Content::Loaded(Box::new(document));
                let asked = self.start_when_loaded.iter().position(|p| *p == entry.path);
                if let Some(asked) = asked {
                    self.start_when_loaded.swap_remove(asked);
                    return self.start(id, false);
                }
            }
            Err(reason) => entry.content = Content::Failed(reason),
        }
        let recheck = self.recheck.remove(&id);
        let check = recheck.then(|| FileEffect::Check(id, entry.path.clone()).into());
        check.into_iter().collect()
    }
}
