//! What the app can be asked to do by name. The menu bar, the shortcuts and the command palette are
//! all made from [`COMMANDS`].
//!
//! The shortcuts are Mockoon's (`libs/menu.ts`), for what Mockaw has.

use mockaw_core::RouteType;
use mockaw_core::openapi::Format;
use rune::{Chord, KeyPlatform, MenuItem, Shortcut, Tx};

use crate::state::{
    Action, BucketChange, CallbackChange, Document, Edit, LibraryAction, OpenEnvironment,
    SaveAction, UpdateAction, View, Workspace,
};
use crate::views::palette::Palette;
use crate::views::{close_menu, dialog_open, environments, library, openapi, preferences};
use crate::{Place, Window};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Command {
    NewEnvironment,
    OpenEnvironment,
    DuplicateEnvironment,
    PreviousEnvironment,
    NextEnvironment,
    CloseEnvironment,
    CloseTab,
    PreviousTab,
    NextTab,
    CopyFromMockoon,
    ImportOpenApi,
    ImportOpenApiUrl,
    ReimportOpenApi,
    ExportJson,
    ExportYaml,
    AddExample,
    Settings,
    CheckForUpdates,
    InstallCli,
    Quit,
    AddHttpRoute,
    AddCrudRoute,
    AddWebSocketRoute,
    AddFolder,
    DuplicateRoute,
    DuplicateRouteTo,
    ToggleRoute,
    DeleteRoute,
    AddResponse,
    AddDataBucket,
    AddCallback,
    StartStop,
    StartStopAll,
    Palette,
    Filter,
    Show(View),
}

/// A command as a menu lists it.
pub(crate) struct Entry {
    pub(crate) command: Command,
    pub(crate) title: &'static str,
    /// Its shortcut, where `mod` is Cmd on macOS and Ctrl elsewhere.
    pub(crate) keys: Option<&'static str>,
    /// The menu of the bar it is in.
    menu: &'static str,
    /// Starts a group of its menu.
    group: bool,
}

const fn entry(
    menu: &'static str,
    command: Command,
    title: &'static str,
    keys: Option<&'static str>,
) -> Entry {
    Entry {
        command,
        title,
        keys,
        menu,
        group: false,
    }
}

const fn group(mut entry: Entry) -> Entry {
    entry.group = true;
    entry
}

/// In the order of the menus.
pub(crate) const COMMANDS: &[Entry] = {
    use Command as C;
    &[
        entry("File", C::NewEnvironment, "New Environment…", Some("mod+n")),
        entry(
            "File",
            C::OpenEnvironment,
            "Open Environment…",
            Some("mod+o"),
        ),
        entry(
            "File",
            C::DuplicateEnvironment,
            "Duplicate Environment…",
            Some("mod+d"),
        ),
        entry(
            "File",
            C::CloseEnvironment,
            "Close Environment",
            Some("mod+f4"),
        ),
        group(entry(
            "File",
            C::PreviousEnvironment,
            "Previous Environment",
            Some("mod+up"),
        )),
        entry(
            "File",
            C::NextEnvironment,
            "Next Environment",
            Some("mod+down"),
        ),
        group(entry(
            "File",
            C::CopyFromMockoon,
            "Copy from Mockoon…",
            None,
        )),
        entry("File", C::ImportOpenApi, "Import OpenAPI…", None),
        entry(
            "File",
            C::ImportOpenApiUrl,
            "Import OpenAPI from a URL…",
            None,
        ),
        entry("File", C::ReimportOpenApi, "Reimport OpenAPI…", None),
        entry("File", C::ExportJson, "Export as OpenAPI (JSON)…", None),
        entry("File", C::ExportYaml, "Export as OpenAPI (YAML)…", None),
        entry("File", C::AddExample, "Add the Example", None),
        group(entry("File", C::Settings, "Settings…", Some("mod+comma"))),
        entry("File", C::CheckForUpdates, "Check for Updates…", None),
        // Only on macOS: elsewhere the package brings the command.
        entry("File", C::InstallCli, "Install the mockaw Command…", None),
        entry("File", C::Quit, "Quit", Some("mod+q")),
        entry(
            "Routes",
            C::AddHttpRoute,
            "Add HTTP Route",
            Some("mod+shift+r"),
        ),
        entry("Routes", C::AddCrudRoute, "Add CRUD Route", None),
        entry("Routes", C::AddWebSocketRoute, "Add WebSocket Route", None),
        entry("Routes", C::AddFolder, "Add Folder", None),
        group(entry(
            "Routes",
            C::DuplicateRoute,
            "Duplicate Route",
            Some("mod+shift+d"),
        )),
        entry(
            "Routes",
            C::DuplicateRouteTo,
            "Duplicate Route to Environment…",
            None,
        ),
        entry("Routes", C::ToggleRoute, "Enable or Disable Route", None),
        entry(
            "Routes",
            C::DeleteRoute,
            "Delete Route",
            Some("mod+alt+shift+u"),
        ),
        group(entry("Routes", C::AddResponse, "Add Response", None)),
        entry("Routes", C::AddDataBucket, "Add Data Bucket", None),
        entry("Routes", C::AddCallback, "Add Callback", None),
        entry(
            "Run",
            C::StartStop,
            "Start, Stop or Restart",
            Some("mod+shift+s"),
        ),
        entry(
            "Run",
            C::StartStopAll,
            "Start, Stop or Restart All",
            Some("mod+shift+a"),
        ),
        entry("View", C::Palette, "Command Palette…", Some("mod+p")),
        entry("View", C::Filter, "Filter the List", Some("mod+shift+f")),
        group(entry("View", C::CloseTab, "Close Tab", Some("mod+w"))),
        entry("View", C::PreviousTab, "Previous Tab", Some("mod+alt+left")),
        entry("View", C::NextTab, "Next Tab", Some("mod+alt+right")),
        group(entry("View", C::Show(View::Routes), "Routes", None)),
        entry("View", C::Show(View::Data), "Data Buckets", None),
        entry("View", C::Show(View::Headers), "Headers", None),
        entry("View", C::Show(View::Callbacks), "Callbacks", None),
        entry("View", C::Show(View::Logs), "Logs", None),
        entry("View", C::Show(View::Proxy), "Proxy", None),
        entry(
            "View",
            C::Show(View::Settings),
            "Environment Settings",
            None,
        ),
    ]
};

/// The shortcut of `command`, as a menu shows it.
pub(crate) fn menu_keys(command: Command) -> Option<String> {
    let entry = COMMANDS.iter().find(|entry| entry.command == command)?;
    let keys = entry.keys?.parse::<Shortcut>().ok()?;
    Some(keys.menu_display())
}

/// The keys of `command` on `platform`, one for each keycap of a tooltip.
pub(crate) fn keycaps(platform: KeyPlatform, command: Command) -> Vec<String> {
    let entry = COMMANDS.iter().find(|entry| entry.command == command);
    let chord = entry.and_then(|entry| entry.keys?.parse::<Chord>().ok());
    chord.map_or_else(Vec::new, |chord| chord.keycaps_on(platform))
}

/// The other Environments that a Route can be copied into.
pub(crate) fn targets(workspace: &Workspace) -> impl Iterator<Item = &OpenEnvironment> {
    let selected = workspace.selected;
    workspace
        .environments
        .iter()
        .filter(move |e| Some(e.id) != selected && e.document().is_some())
}

/// Whether there is something for `command` to act on.
pub(crate) fn available(workspace: &Workspace, command: Command) -> bool {
    use Command as C;
    let loaded = workspace.document();
    let route = loaded.and_then(Document::selected_route);
    match command {
        C::NewEnvironment
        | C::OpenEnvironment
        | C::CopyFromMockoon
        | C::ImportOpenApi
        | C::ImportOpenApiUrl
        | C::AddExample
        | C::Settings
        | C::CheckForUpdates
        | C::Quit
        | C::Palette => true,
        C::InstallCli => workspace.app_command.is_some(),
        C::CloseEnvironment => workspace.selected.is_some(),
        C::PreviousEnvironment | C::NextEnvironment => workspace.environments.len() > 1,
        C::StartStop => workspace
            .selected_environment()
            .and_then(|e| e.control()?.ready())
            .is_some(),
        C::StartStopAll => !workspace.control_all().1.is_empty(),
        C::DuplicateRoute | C::ToggleRoute | C::DeleteRoute | C::AddResponse => route.is_some(),
        C::CloseTab => workspace.view == View::Routes && route.is_some(),
        C::DuplicateRouteTo => route.is_some() && targets(workspace).next().is_some(),
        C::Filter => match workspace.view {
            View::Routes => loaded.is_some_and(|d| !d.environment.root_children.is_empty()),
            View::Logs => workspace
                .selected_environment()
                .is_some_and(|e| e.document().is_some() && !e.logs.is_empty()),
            _ => false,
        },
        C::DuplicateEnvironment
        | C::ReimportOpenApi
        | C::ExportJson
        | C::ExportYaml
        | C::AddHttpRoute
        | C::AddCrudRoute
        | C::AddWebSocketRoute
        | C::AddFolder
        | C::AddDataBucket
        | C::AddCallback
        | C::PreviousTab
        | C::NextTab
        | C::Show(_) => loaded.is_some(),
    }
}

/// The menu `entry` is in on `platform`: `None` for one that is not listed there, and the app menu
/// of macOS as `""`.
fn menu_of(platform: KeyPlatform, entry: &Entry) -> Option<&'static str> {
    match (platform, entry.command) {
        // The system brings its own Quit, and only macOS leaves the command to be installed.
        (KeyPlatform::Mac, Command::Quit)
        | (KeyPlatform::Windows | KeyPlatform::Linux, Command::InstallCli) => None,
        (KeyPlatform::Mac, Command::Settings | Command::CheckForUpdates | Command::InstallCli) => {
            Some("")
        }
        _ => Some(entry.menu),
    }
}

/// The items of the menu bar. The Edit and Window menus of macOS are Rune's standard ones.
pub(crate) fn menu_items(platform: KeyPlatform, workspace: &Workspace) -> Vec<MenuItem<Window>> {
    let mut items = Vec::new();
    for entry in COMMANDS {
        let Some(menu) = menu_of(platform, entry) else {
            continue;
        };
        if entry.group && !menu.is_empty() {
            items.push(MenuItem::separator().menu(menu));
        }
        let command = entry.command;
        // Left out, not greyed out, where there is no command to install.
        if command == Command::InstallCli && !available(workspace, command) {
            continue;
        }
        let mut item = MenuItem::with_action(entry.title, move |window: &mut Window, tx| {
            run(window, command, tx);
        })
        .id(format!("{command:?}"))
        .enabled(available(workspace, command));
        if !menu.is_empty() {
            item = item.menu(menu);
        }
        if let Some(keys) = entry.keys.and_then(|keys| keys.parse::<Shortcut>().ok()) {
            // The field with the keyboard gets the keys first, so that no shortcut breaks typing.
            item = item.key_equivalent(keys).keys_first();
        }
        items.push(item);
    }
    items
}

fn start_or_stop_all(window: &mut Window, tx: &mut Tx) {
    for action in window.workspace.control_all().1 {
        window.dispatch(Action::Server(action), tx);
    }
}

/// Selects the Environment listed before or after the selected one, without going round.
fn step_environment(window: &mut Window, down: bool, tx: &mut Tx) {
    let workspace = &window.workspace;
    let (mut environments, stopped) = workspace.listed();
    environments.extend(stopped);
    let selected = environments
        .iter()
        .position(|e| Some(e.id) == workspace.selected);
    let next = selected.and_then(|i| if down { Some(i + 1) } else { i.checked_sub(1) });
    if let Some(id) = next.and_then(|i| environments.get(i)).map(|e| e.id) {
        window.dispatch(Action::Select(id), tx);
    }
}

/// Shows the tab before or after the one that is shown, without going round.
fn step_tab(window: &mut Window, next: bool, tx: &mut Tx) {
    let workspace = &window.workspace;
    let (Some(entry), Some(document)) = (workspace.selected_environment(), workspace.document())
    else {
        return;
    };
    let fixed = [View::Routes, View::Logs, entry.setup].map(Action::Show);
    let shown = match (workspace.view, &document.route) {
        (View::Routes, Some(route)) => document.open.iter().position(|r| r == route).map(|i| i + 3),
        (View::Routes, None) => Some(0),
        (View::Logs, _) => Some(1),
        _ => Some(2),
    };
    let to = shown.and_then(|i| if next { Some(i + 1) } else { i.checked_sub(1) });
    let open = document.open.iter().cloned().map(Action::SelectRoute);
    if let Some(action) = to.and_then(|i| fixed.into_iter().chain(open).nth(i)) {
        window.dispatch(action, tx);
    }
}

/// Shows `view` if something else is shown, then edits what it shows.
fn add(window: &mut Window, view: View, edit: Edit, tx: &mut Tx) {
    if window.workspace.view != view {
        window.dispatch(Action::Show(view), tx);
    }
    window.dispatch(Action::Edit(edit), tx);
}

/// Shows the list of Routes, if it is not in sight.
fn show_list(window: &mut Window, tx: &mut Tx) {
    let shown = match window.place() {
        Place::Routes => true,
        Place::Route => window.list_beside.get(),
        _ => false,
    };
    if !shown {
        window.dispatch(Action::Show(View::Routes), tx);
    }
}

/// Puts the cursor in the filter of the list that the view has.
fn focus_filter(window: &mut Window, tx: &mut Tx) {
    let key = if window.workspace.view == View::Logs {
        "log-filter"
    } else {
        show_list(window, tx);
        "filter"
    };
    tx.focus_when_shown(key, true);
}

/// Edits the selected Route, which is shown first if something else is.
fn edit_route(window: &mut Window, edit: fn(String) -> Edit, tx: &mut Tx) {
    let route = window.workspace.document().and_then(|d| d.route.clone());
    if let Some(uuid) = route {
        if window.workspace.view != View::Routes {
            window.dispatch(Action::SelectRoute(uuid.clone()), tx);
        }
        window.dispatch(Action::Edit(edit(uuid)), tx);
    }
}

fn on_routes(window: &mut Window, command: Command, tx: &mut Tx) {
    use Command as C;
    let add_route = |window: &mut Window, kind, tx: &mut Tx| {
        add(window, View::Routes, Edit::AddRoute(kind, None), tx);
    };
    match command {
        C::AddHttpRoute => add_route(window, RouteType::Http, tx),
        C::AddCrudRoute => add_route(window, RouteType::Crud, tx),
        C::AddWebSocketRoute => add_route(window, RouteType::Ws, tx),
        C::AddFolder => {
            show_list(window, tx);
            window.dispatch(Action::Edit(Edit::AddFolder(None)), tx);
        }
        C::DuplicateRoute => edit_route(window, Edit::Duplicate, tx),
        C::ToggleRoute => edit_route(window, Edit::ToggleRoute, tx),
        C::DeleteRoute => edit_route(window, Edit::Delete, tx),
        C::DuplicateRouteTo => window.duplicating = true,
        C::AddResponse => edit_route(window, |_| Edit::AddResponse, tx),
        C::PreviousTab => step_tab(window, false, tx),
        C::NextTab => step_tab(window, true, tx),
        C::CloseTab => {
            let route = window.workspace.document().and_then(|d| d.route.clone());
            if let Some(route) = route {
                window.dispatch(Action::CloseRoute(route), tx);
            }
        }
        _ => {}
    }
}

/// Opens, closes, copies and exports Environments.
fn on_files(window: &mut Window, command: Command, tx: &mut Tx) {
    use Command as C;
    let selected = window.workspace.selected;
    match command {
        C::NewEnvironment => environments::choose_new_file(window, tx),
        C::OpenEnvironment => environments::choose_files(window, tx),
        C::DuplicateEnvironment => {
            if let Some(id) = selected {
                library::choose_copy(window, id, false, tx);
            }
        }
        C::CloseEnvironment => {
            if let Some(id) = selected {
                window.dispatch(Action::Save(SaveAction::Close(id)), tx);
            }
        }
        C::CopyFromMockoon => {
            let find = Action::Library(LibraryAction::FindMockoon(None));
            window.dispatch(find, tx);
        }
        C::ImportOpenApi => library::choose_specification(window, tx),
        C::ImportOpenApiUrl => openapi::ask(window, None, tx),
        C::ReimportOpenApi => {
            if let Some(id) = window.workspace.selected {
                openapi::ask(window, Some(id), tx);
            }
        }
        C::ExportJson | C::ExportYaml => {
            let yaml = command == C::ExportYaml;
            let format = if yaml {
                Format::Yaml
            } else {
                Format::PrettyJson
            };
            if let Some(id) = selected {
                library::choose_export(window, id, format, tx);
            }
        }
        C::AddExample => window.dispatch(Action::Library(LibraryAction::Example), tx),
        _ => {}
    }
}

/// Carries out `command`, unless a dialog is in the way or there is nothing for it to act on.
pub(crate) fn run(window: &mut Window, command: Command, tx: &mut Tx) {
    use Command as C;
    close_menu(window);
    if command == C::Palette {
        if window.palette.take().is_none() && !dialog_open(window) {
            window.palette = Some(Palette::default());
        }
        return;
    }
    if (command != C::Quit && dialog_open(window)) || !available(&window.workspace, command) {
        return;
    }
    match command {
        C::NewEnvironment
        | C::OpenEnvironment
        | C::DuplicateEnvironment
        | C::CloseEnvironment
        | C::CopyFromMockoon
        | C::ImportOpenApi
        | C::ImportOpenApiUrl
        | C::ReimportOpenApi
        | C::ExportJson
        | C::ExportYaml
        | C::AddExample => on_files(window, command, tx),
        C::PreviousEnvironment => step_environment(window, false, tx),
        C::NextEnvironment => step_environment(window, true, tx),
        C::Settings => preferences::open(window),
        C::CheckForUpdates => window.dispatch(Action::AppUpdate(UpdateAction::Ask), tx),
        C::InstallCli => {
            window.dispatch(Action::Library(LibraryAction::InstallCli), tx);
        }
        C::Quit => {
            if window.may_quit(tx) {
                tx.quit();
            }
        }
        C::AddDataBucket => add(window, View::Data, Edit::Bucket(BucketChange::Add), tx),
        C::AddCallback => add(
            window,
            View::Callbacks,
            Edit::Callback(CallbackChange::Add),
            tx,
        ),
        C::StartStop => {
            let environment = window.workspace.selected_environment();
            let ready = environment.and_then(|e| Some(e.control()?.ready()?.action(e.id)));
            if let Some(action) = ready {
                window.dispatch(Action::Server(action), tx);
            }
        }
        C::StartStopAll => start_or_stop_all(window, tx),
        C::Filter => focus_filter(window, tx),
        C::Show(view) => window.dispatch(Action::Show(view), tx),
        _ => on_routes(window, command, tx),
    }
}

#[cfg(test)]
mod tests {
    use rune::MenuLocation;

    use super::*;

    /// Each menu with the titles of its items, `-` for a separator.
    fn menus(platform: KeyPlatform) -> Vec<(String, Vec<String>)> {
        let mut menus: Vec<(String, Vec<String>)> = Vec::new();
        for item in menu_items(platform, &Workspace::default()) {
            let menu = match item.location() {
                MenuLocation::Named(menu) => menu.clone(),
                _ => "App".to_owned(),
            };
            let title = if item.is_separator() {
                "-".to_owned()
            } else {
                item.title().to_owned()
            };
            match menus.iter_mut().find(|(name, _)| *name == menu) {
                Some((_, items)) => items.push(title),
                None => menus.push((menu, vec![title])),
            }
        }
        menus
    }

    fn file(rest: &[&str]) -> Vec<String> {
        let file = [
            "New Environment…",
            "Open Environment…",
            "Duplicate Environment…",
            "Close Environment",
            "-",
            "Previous Environment",
            "Next Environment",
            "-",
            "Copy from Mockoon…",
            "Import OpenAPI…",
            "Import OpenAPI from a URL…",
            "Reimport OpenAPI…",
            "Export as OpenAPI (JSON)…",
            "Export as OpenAPI (YAML)…",
            "Add the Example",
        ];
        file.iter().chain(rest).map(|&t| t.to_owned()).collect()
    }

    #[test]
    fn macos_has_the_settings_in_the_app_menu_and_leaves_quit_to_the_system() {
        let menus = menus(KeyPlatform::Mac);
        let names: Vec<&str> = menus.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, ["File", "App", "Routes", "Run", "View"]);
        assert_eq!(menus[0].1, file(&[]));
        assert_eq!(menus[1].1, ["Settings…", "Check for Updates…"]);
    }

    #[test]
    fn windows_and_linux_have_the_settings_and_quit_in_the_file_menu() {
        for platform in [KeyPlatform::Windows, KeyPlatform::Linux] {
            let menus = menus(platform);
            let names: Vec<&str> = menus.iter().map(|(name, _)| name.as_str()).collect();
            assert_eq!(names, ["File", "Routes", "Run", "View"]);
            assert_eq!(
                menus[0].1,
                file(&["-", "Settings…", "Check for Updates…", "Quit"])
            );
        }
    }

    #[test]
    fn the_command_is_offered_on_macos_where_there_is_one_to_install() {
        let mut installable = Workspace::default();
        installable.app_command = Some("/Applications/Mockaw.app/Contents/Helpers/mockaw".into());
        let offered = |platform, workspace: &Workspace| {
            let items = menu_items(platform, workspace);
            let titles: Vec<&str> = items.iter().map(MenuItem::title).collect();
            let at = titles
                .iter()
                .position(|&t| t == "Install the mockaw Command…");
            // Beside "Check for Updates…".
            at.is_some_and(|at| titles[at - 1] == "Check for Updates…")
        };
        assert!(offered(KeyPlatform::Mac, &installable));
        assert!(!offered(KeyPlatform::Mac, &Workspace::default()));
        assert!(!offered(KeyPlatform::Windows, &installable));
        assert!(!offered(KeyPlatform::Linux, &installable));
        // The palette lists what is available.
        assert!(available(&installable, Command::InstallCli));
        assert!(!available(&Workspace::default(), Command::InstallCli));
    }

    #[test]
    fn a_tooltip_shows_the_keys_of_the_platform() {
        let keys = |platform| keycaps(platform, Command::StartStop).join(" ");
        assert_eq!(keys(KeyPlatform::Mac), "⇧ ⌘ S");
        assert_eq!(keys(KeyPlatform::Windows), "Ctrl Shift S");
        assert_eq!(keys(KeyPlatform::Linux), "Ctrl Shift S");
        // Every shortcut can be shown.
        for entry in COMMANDS.iter().filter(|entry| entry.keys.is_some()) {
            assert!(
                !keycaps(KeyPlatform::Mac, entry.command).is_empty(),
                "{}",
                entry.title
            );
        }
    }

    #[test]
    fn every_shortcut_is_one_and_is_used_once() {
        let mut seen = Vec::new();
        for entry in COMMANDS {
            let Some(keys) = entry.keys else {
                continue;
            };
            assert!(keys.parse::<Shortcut>().is_ok(), "{keys}");
            assert!(!seen.contains(&keys), "{keys}");
            seen.push(keys);
        }
    }
}
