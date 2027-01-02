//! The desktop app.

pub mod form;
#[cfg(windows)]
pub mod install;
#[cfg(windows)]
mod product;
pub mod state;
pub mod terminal;
pub mod update;

mod background;
mod files;
mod jobs;
mod mockoon;
mod motion;
mod store;
mod theme;
mod views;
mod watch;

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

pub use background::Places;
pub use mockaw_core::APP_ID;
use mockaw_server::AdminApi;
pub use mockoon::mockoon_folders;
use rune::{
    App, AppHandle, AppSpec, CloseResponse, ColorScheme, KeyPlatform, LiveRegion, QuitReason,
    QuitResponse, TextEdit, Tx,
};
use rune_kit::{ComboboxState, MenubarState, SelectState, SortableState};

use crate::background::Background;
use crate::form::Form;
use crate::motion::{Side, side};
use crate::state::{
    Action, BackgroundEffect, Effect, EnvironmentId, HarExport, LibraryAction, LogsAction,
    SaveAction, ThemeChoice, UpdateAction, View, WatchMode, WindowEffect, Workspace,
};
use crate::views::commands::{self, COMMANDS};
use crate::views::openapi::Source;
use crate::views::palette::Palette;
use crate::views::preferences::PreferenceFields;
use crate::views::{Half, Menu, MenuAt, New, Tab};

const TITLE: &str = "Mockaw";
const SIZE: (f32, f32) = (1100.0, 720.0);
const MIN_SIZE: (f32, f32) = (900.0, 560.0);

/// The system's own fonts: none are built into the app.
const SANS: &str = if cfg!(target_os = "macos") {
    "System Font"
} else if cfg!(windows) {
    "Segoe UI"
} else {
    "Cantarell, Ubuntu, Noto Sans, DejaVu Sans, Liberation Sans"
};

/// The Folder whose name is being typed, and the name it had.
struct Renaming {
    uuid: String,
    edit: TextEdit,
    original: String,
}

/// What the panel shows, in the order of the tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Place {
    Routes,
    Logs,
    Setup,
    Route,
}

/// What a notice has too little room for.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Listing {
    Messages,
    Repairs(EnvironmentId),
    LeftOut(EnvironmentId),
    Problems(EnvironmentId),
}

/// The state of the window.
pub struct Window {
    pub workspace: Workspace,
    /// The text in the editable fields.
    pub form: Form,
    background: Option<Background>,
    /// The menu that is open, and where. Every command closes it.
    menu: Option<(Menu, MenuAt)>,
    /// What is being typed to find a Response, and when the last of it was.
    typed: Option<(String, f64)>,
    renaming: Option<Renaming>,
    /// Which lists of choices are open.
    selects: HashMap<String, SelectState>,
    /// The searchable lists of choices.
    comboboxes: HashMap<&'static str, ComboboxState>,
    /// Where the view that is shown lies from the one before it.
    view_side: Side,
    /// Which part of the selected Response is shown.
    response_tab: Tab,
    response_side: Side,
    /// Whether the selected Callback shows its headers, not its body.
    callback_headers: bool,
    callback_side: Side,
    /// Drags in the Route list.
    sortable: SortableState,
    /// The list that is shown in full over the window.
    listing: Option<Listing>,
    /// What the field above the Environments finds, while there are many.
    find: TextEdit,
    /// Whether the list of Environments is in use with the pointer, and with the keyboard.
    list_in_use: [bool; 2],
    /// Where an `OpenAPI` specification is to be read from, while that is asked.
    specification: Option<Source>,
    /// The fields of the settings dialog, while it is open.
    preferences: Option<PreferenceFields>,
    /// Whether the last frame had room for the list of Routes beside a Route.
    list_beside: Cell<bool>,
    /// What the tabs of the open Routes do after the last thing done.
    tabs_move: motion::Tabs,
    /// Which side of an exchange the Logs view shows, whichever request is selected.
    log_half: Half,
    log_side: Side,
    /// An export with sensitive data that still waits to be confirmed.
    confirm_export: Option<HarExport>,
    /// The parts of a request and its answer that are folded, whichever request is shown.
    folded: HashSet<&'static str>,
    /// The menu bar in the window, where the system shows none.
    menubar: MenubarState,
    /// The command palette, while it is open.
    palette: Option<Palette>,
    /// Whether the dialog that copies the selected Route elsewhere is open.
    duplicating: bool,
    /// The window's title, which names the selected Environment.
    title: String,
    /// What sets the system's menu bar, and which commands it last showed as available.
    system_menu: Option<(AppHandle<Window>, Vec<bool>)>,
}

impl Window {
    fn new(workspace: Workspace) -> Self {
        Self {
            workspace,
            form: Form::default(),
            background: None,
            menu: None,
            typed: None,
            renaming: None,
            selects: HashMap::new(),
            comboboxes: HashMap::new(),
            view_side: Side::default(),
            response_tab: Tab::default(),
            response_side: Side::default(),
            callback_headers: false,
            callback_side: Side::default(),
            sortable: SortableState::default(),
            listing: None,
            find: TextEdit::default(),
            list_in_use: [false; 2],
            specification: None,
            preferences: None,
            list_beside: Cell::new(true),
            tabs_move: motion::Tabs::default(),
            log_half: Half::default(),
            log_side: Side::default(),
            confirm_export: None,
            folded: HashSet::new(),
            menubar: MenubarState::default(),
            palette: None,
            duplicating: false,
            title: TITLE.to_owned(),
            system_menu: None,
        }
    }

    /// What the panel shows.
    fn place(&self) -> Place {
        let route = self.workspace.document().and_then(|d| d.route.as_ref());
        match self.workspace.view {
            View::Routes if route.is_some() => Place::Route,
            View::Routes => Place::Routes,
            View::Logs => Place::Logs,
            _ => Place::Setup,
        }
    }

    fn route(&self) -> Option<&String> {
        self.workspace.document()?.route.as_ref()
    }

    fn response(&self) -> Option<&String> {
        self.workspace.document()?.response.as_ref()
    }

    /// Applies `action`. The keyboard stays in Logs if it takes the focused request away.
    fn change(&mut self, action: Action, tx: &mut Tx) -> Vec<Effect> {
        let takes = matches!(
            action,
            Action::Logs(LogsAction::Arrived(..) | LogsAction::Clear | LogsAction::Purged(_))
        );
        let focused = views::focused_request(self, tx).filter(|_| takes);
        let effects = self.workspace.apply(action);
        if let Some(request) = focused {
            views::keep_focus(self, &request, tx);
        }
        effects
    }

    /// Applies `action` and carries out what follows from it. The keyboard goes to what it adds.
    pub fn dispatch(&mut self, action: Action, tx: &mut Tx) {
        let new = New::of(&action);
        self.carry_out(action, tx);
        if let Some(new) = new {
            views::fill(self, new, tx);
        }
    }

    fn carry_out(&mut self, action: Action, tx: &mut Tx) {
        motion::pace(&action, tx);
        self.tabs_move = match action {
            Action::CloseRoute(_) => motion::Tabs::Slide,
            _ => motion::Tabs::Jump,
        };
        let selects = matches!(action, Action::SelectRoute(_));
        // What is shown of another request did not come from a tab. New ones leave it as it is.
        let arrived = matches!(action, Action::Logs(LogsAction::Arrived(..)));
        let elsewhere = matches!(action, Action::Logs(_)) && !arrived;
        let before = (self.place(), self.workspace.view, self.route().cloned());
        let response = self.response().cloned();
        let effects = self.change(action, tx);
        // A list that is gone does not come back unasked.
        if views::listed(self).is_none() {
            self.listing = None;
        }
        let place = self.place();
        if elsewhere {
            self.log_side = Side::Same;
        }
        if place != before.0 {
            self.view_side = side(before.0, place);
        } else if place == Place::Route && selects {
            // From Route to Route is done all day.
            tx.instant();
        }
        if (place, self.workspace.view) != (before.0, before.1) {
            self.response_side = Side::Same;
            self.callback_side = Side::Same;
            self.log_side = Side::Same;
        }
        if let Some(route) = self
            .route()
            .filter(|&route| Some(route) != before.2.as_ref())
        {
            views::reveal_tab(route, tx);
        }
        // Its list starts at the top whenever it comes into view.
        let now = (place, self.workspace.view, self.route().cloned());
        let moved = self.response() != response.as_ref() || now != before;
        if let Some(shown) = self.response().filter(|_| moved) {
            views::reveal_response(shown, tx);
        }
        self.form.sync(&self.workspace);
        for effect in effects {
            match effect {
                Effect::Window(effect) => self.perform(effect, tx),
                Effect::Background(effect) => self.send(effect),
            }
        }
        self.update_menu();
        self.update_title(tx);
    }

    /// The window's own work.
    fn perform(&mut self, effect: WindowEffect, tx: &mut Tx) {
        match effect {
            WindowEffect::Announce(text) => tx.announce(text, LiveRegion::Polite),
            WindowEffect::Copy(text) => tx.copy(text),
            WindowEffect::Quit => tx.quit(),
            WindowEffect::Relaunch => tx.relaunch(),
            WindowEffect::Theme(theme) => tx.set_color_scheme(match theme {
                ThemeChoice::System => ColorScheme::System,
                ThemeChoice::Dark => ColorScheme::Dark,
                ThemeChoice::Light => ColorScheme::Light,
            }),
            WindowEffect::AskDestination(specification) => {
                views::ask_destination(self, &specification, tx);
            }
        }
    }

    /// As Mockoon does: the app's name and the selected Environment's.
    fn update_title(&mut self, tx: &mut Tx) {
        let selected = self.workspace.selected_environment();
        let title = selected.map_or_else(
            || TITLE.to_owned(),
            |environment| format!("{TITLE} - {}", environment.name()),
        );
        if self.title != title {
            tx.set_title(title.clone());
            self.title = title;
        }
    }

    /// Greys out in the system's menu bar what cannot be done now.
    fn update_menu(&mut self) {
        let Some((handle, shown)) = &mut self.system_menu else {
            return;
        };
        let available = availability(&self.workspace);
        if *shown != available {
            let items = commands::menu_items(KeyPlatform::current(), &self.workspace);
            *shown = available;
            // Fails only without a system menu bar to set. An item left as it was does nothing
            // if it cannot.
            drop(handle.set_menu(items));
        }
    }

    /// Whether the app can end now. Otherwise the unsaved files are written first, and the app
    /// ends once they are.
    fn may_quit(&mut self, tx: &mut Tx) -> bool {
        let saved = self.workspace.unsaved().next().is_none();
        if !saved {
            self.dispatch(Action::Save(SaveAction::Quit), tx);
        }
        saved
    }

    /// Applies `action` where there is no frame to draw yet or any more.
    fn apply(&mut self, action: Action) {
        for effect in self.workspace.apply(action) {
            match effect {
                // It needs a frame.
                Effect::Window(_) => {}
                Effect::Background(effect) => self.send(effect),
            }
        }
    }

    fn send(&mut self, effect: BackgroundEffect) {
        let sent = self.background.as_ref().map(|b| b.send(effect));
        if let Some(Err(message)) = sent {
            self.workspace.apply(Action::Failed(message));
        }
    }
}

/// A file is dragged onto the window, or away from it.
fn file_dragged(window: &mut Window, entered: bool, tx: &mut Tx) {
    if entered && views::dialog_open(window) {
        let words = "Close the dialog before you drop files".to_owned();
        window.dispatch(Action::Library(LibraryAction::Tell(words)), tx);
    }
}

/// Passes what the background reports to the window.
fn deliver(handle: AppHandle<Window>) -> impl Fn(Action) + Send + Sync + 'static {
    move |action| {
        // Does not redraw for what is not on screen.
        handle.update_if(move |window: &mut Window, tx| {
            let redraw = window.workspace.changes_the_window(&action);
            window.dispatch(action, tx);
            redraw
        });
    }
}

/// What the window starts with: the settings, read before the first frame so that it is drawn in
/// the chosen theme.
fn workspace(places: &Places) -> Workspace {
    let (settings, problem) = store::read_settings(places.data.as_deref());
    // One token for as long as the app runs, so that a client keeps working over restarts.
    let mut admin = AdminApi::default();
    let token = admin.ensure_token().ok().and(admin.token);
    let mut workspace = Workspace::configured(settings, places.data.clone(), token, problem);
    workspace.update.install = places.update.as_ref().map(|source| source.install);
    workspace
}

fn availability(workspace: &Workspace) -> Vec<bool> {
    let available = |e: &commands::Entry| commands::available(workspace, e.command);
    COMMANDS.iter().map(available).collect()
}

/// What was asked for when the app was started.
#[derive(Clone, Debug, Default)]
pub struct Launch {
    /// Environment Files to open besides the remembered ones, and specifications to import.
    pub files: Vec<PathBuf>,
    /// Whether their Mock Servers start as soon as they are read.
    pub start: bool,
}

/// What is for one system only.
fn on_this_system(app: App<Window>) -> App<Window> {
    // Elsewhere the system's own titlebar is above the strip with the tabs.
    #[cfg(target_os = "macos")]
    let app = app.titlebar(rune::Titlebar::new(theme::size::STRIP).traffic_lights(20.0, 12.0));
    // Loading Mesa's Vulkan drivers more than doubles the memory the app uses, so on Linux it draws
    // with the CPU. `RUNE_CPU_FIRST=auto` uses the GPU again.
    #[cfg(target_os = "linux")]
    let app = app.cpu_first(rune::CpuFirst::Only);
    app
}

/// Nothing open, but what the menu offers to install, which it shows from the start.
fn empty_workspace() -> Workspace {
    let mut empty = Workspace::default();
    empty.app_command = terminal::bundled_here();
    empty
}

/// The app.
pub fn app(places: Places, launch: impl FnOnce() -> Launch + 'static) -> App<Window> {
    let spec = AppSpec {
        min_size: Some(MIN_SIZE),
        families: (SANS, "ui-monospace"),
        ..AppSpec::without_init(TITLE, SIZE, views::root)
    };
    let empty = empty_workspace();
    // The system's menu bar, on macOS and Windows.
    let app = commands::menu_items(KeyPlatform::current(), &empty)
        .into_iter()
        .fold(App::new(spec), App::menu_item)
        .on_close_request(|window: &mut Window, tx| {
            if window.may_quit(tx) {
                CloseResponse::Close
            } else {
                CloseResponse::Defer
            }
        })
        .on_quit_request_with_reason(|window: &mut Window, reason, tx| {
            // The system does not wait for an answer when the session ends.
            if reason == QuitReason::SessionEnd || window.may_quit(tx) {
                QuitResponse::Quit
            } else {
                QuitResponse::Defer
            }
        })
        .on_quit(|window, _| {
            window.apply(Action::Save(SaveAction::Flush));
            if let Some(background) = &mut window.background {
                background.close();
            }
        })
        .on_file_drag(file_dragged)
        .on_key_capture(motion::typed)
        // macOS: "Open With" and files dropped on the Dock icon.
        .on_open_files(|window: &mut Window, paths, tx| {
            window.dispatch(Action::Open(paths.to_vec()), tx);
        });
    let app = on_this_system(app);
    let handle = app.handle();
    app.init(move || {
        let deliver = deliver(handle.clone());
        let mut window = Window::new(workspace(&places));
        window.system_menu = Some((handle, availability(&empty)));
        window.workspace.app_command.clone_from(&empty.app_command);
        let watching = window.workspace.settings.watch != WatchMode::Off;
        match Background::start(places, watching, deliver) {
            Ok(background) => window.background = Some(background),
            Err(error) => {
                let message = format!("Cannot start the background task: {error}");
                window.workspace.apply(Action::Failed(message));
            }
        }
        let Launch { files, start } = launch();
        if start {
            window
                .workspace
                .apply(Action::StartWhenLoaded(files.clone()));
        }
        window.apply(Action::Launch(files));
        window.apply(Action::AppUpdate(UpdateAction::Launched));
        window
    })
}
