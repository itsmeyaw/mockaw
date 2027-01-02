//! The application state: actions in, state and effects out. No window.

use std::io::{Read as _, Write as _};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::Arc;

use mockaw_core::{Environment, Method, Opened, RouteType};
use mockaw_desktop::state::{
    Action, BackgroundEffect, Content, DiskAction, Dismiss, Document, Edit, Effect, EnvironmentId,
    FileEffect, ImportStep, Install, Job, LibraryAction, LogsAction, MAX_PROBLEMS, OnDisk, Release,
    Remembered, Report, ResponseField, RouteField, SaveAction, Server, ServerAction, ServerEffect,
    Setting, Settings, Step, UpdateAction, UpdateEffect, View, WatchMode, WindowEffect, Workspace,
};
use mockaw_server::{MockServer, OpenedFile, Options, Transactions};

fn paths(names: &[&str]) -> Vec<PathBuf> {
    names.iter().map(PathBuf::from).collect()
}

fn remembered(paths: Vec<PathBuf>) -> Remembered {
    Remembered {
        paths,
        ..Remembered::default()
    }
}

/// What is saved to be remembered.
fn list_of(effects: &[Effect]) -> Option<&Remembered> {
    effects.iter().find_map(|e| match e {
        Effect::Background(BackgroundEffect::File(FileEffect::SaveList(remembered))) => {
            Some(&**remembered)
        }
        _ => None,
    })
}

fn saved(effects: &[Effect]) -> Option<&Vec<PathBuf>> {
    list_of(effects).map(|remembered| &remembered.paths)
}

/// A workspace whose list has been read and held `listed`, with every file loaded.
fn workspace(listed: &[&str]) -> Workspace {
    let mut workspace = Workspace::default();
    workspace.apply(Action::Launch(Vec::new()));
    let effects = workspace.apply(Action::ListRead {
        remembered: remembered(paths(listed)),
        problem: None,
        writable: true,
    });
    for effect in effects {
        if let Effect::Background(BackgroundEffect::Load(id, _)) = effect {
            load(&mut workspace, id);
        }
    }
    workspace
}

#[expect(clippy::expect_used, reason = "a test helper fails the test")]
fn load(workspace: &mut Workspace, id: EnvironmentId) {
    let json = r#"{"lastMigration":33,"name":"Shop","port":3000}"#;
    let opened = Environment::parse(json).expect("an Environment");
    workspace.apply(Action::Loaded(id, Ok(Box::new(opened))));
}

fn open_paths(workspace: &Workspace) -> Vec<PathBuf> {
    workspace
        .environments
        .iter()
        .map(|e| e.path.clone())
        .collect()
}

#[test]
fn files_asked_for_at_launch_come_after_the_remembered_ones_and_are_selected() {
    let mut workspace = Workspace::default();
    let effects = workspace.apply(Action::Launch(paths(&["/b", "/a"])));
    assert!(matches!(
        effects[..],
        [Effect::Background(BackgroundEffect::ReadList)]
    ));

    let effects = workspace.apply(Action::ListRead {
        remembered: remembered(paths(&["/a"])),
        problem: None,
        writable: true,
    });

    assert_eq!(open_paths(&workspace), paths(&["/a", "/b"]));
    assert_eq!(saved(&effects), Some(&paths(&["/a", "/b"])));
    // `/b` was named first.
    let selected = workspace.selected_environment().expect("a selection");
    assert_eq!(selected.path, PathBuf::from("/b"));
}

#[test]
fn nothing_is_saved_before_the_list_is_read_or_when_it_must_not_be() {
    let mut workspace = Workspace::default();
    workspace.apply(Action::Launch(Vec::new()));
    let effects = workspace.apply(Action::Open(paths(&["/b"])));
    assert_eq!(saved(&effects), None);
    let effects = workspace.apply(Action::ListRead {
        remembered: remembered(paths(&["/a"])),
        problem: None,
        writable: true,
    });
    assert_eq!(saved(&effects), Some(&paths(&["/a", "/b"])));

    let mut workspace = Workspace::default();
    workspace.apply(Action::ListRead {
        remembered: remembered(Vec::new()),
        problem: Some("unreadable".to_owned()),
        writable: false,
    });
    let effects = workspace.apply(Action::Open(paths(&["/a"])));
    assert_eq!(saved(&effects), None);
    assert_eq!(workspace.messages, ["unreadable"]);
}

#[test]
fn opening_an_open_file_selects_it_and_remembers_that() {
    let mut workspace = workspace(&["/a", "/b"]);
    let effects = workspace.apply(Action::Open(paths(&["/b"])));
    assert_eq!(effects.len(), 1, "{effects:?}");
    let remembered = list_of(&effects).expect("the list is saved");
    assert_eq!(remembered.selected, Some(PathBuf::from("/b")));
    assert_eq!(open_paths(&workspace).len(), 2);
    let selected = workspace.selected_environment().expect("a selection");
    assert_eq!(selected.path, PathBuf::from("/b"));

    let effects = workspace.apply(Action::Open(paths(&["/b"])));
    assert!(effects.is_empty(), "{effects:?}");
}

#[test]
fn a_start_is_asked_for_once_and_closing_stops_the_server() {
    let mut workspace = workspace(&["/a", "/b"]);
    let id = workspace.environments[0].id;

    let effects = workspace.apply(Action::Server(ServerAction::Start(id)));
    assert!(matches!(
        effects[..],
        [Effect::Background(BackgroundEffect::Server(
            _,
            ServerEffect::Start { .. }
        ))]
    ));
    assert!(
        workspace
            .apply(Action::Server(ServerAction::Start(id)))
            .is_empty()
    );
    assert!(
        workspace
            .apply(Action::Server(ServerAction::Restart(id)))
            .is_empty()
    );

    let effects = workspace.apply(Action::Server(ServerAction::Started(id, Ok(3000))));
    assert!(matches!(
        effects[..],
        [Effect::Window(WindowEffect::Announce(_))]
    ));
    assert_eq!(
        workspace.environments[0].server,
        Server::Running { port: 3000 }
    );

    let effects = workspace.apply(Action::Save(SaveAction::Close(id)));
    assert!(matches!(
        effects[..],
        [
            Effect::Background(BackgroundEffect::Server(_, ServerEffect::Stop)),
            Effect::Background(BackgroundEffect::Forget(..)),
            Effect::Background(BackgroundEffect::File(FileEffect::SaveList(_)))
        ]
    ));
    assert_eq!(open_paths(&workspace), paths(&["/b"]));
    assert_eq!(workspace.selected, Some(workspace.environments[0].id));
    // The late answer for the closed one is ignored.
    assert!(
        workspace
            .apply(Action::Server(ServerAction::Stopped(id)))
            .is_empty()
    );
}

#[test]
fn server_problems_are_kept_up_to_a_limit_and_cleared_by_a_new_start() {
    let mut workspace = workspace(&["/a"]);
    let id = workspace.environments[0].id;
    workspace.apply(Action::Server(ServerAction::Start(id)));
    for number in 0..MAX_PROBLEMS + 5 {
        workspace.apply(Action::ServerProblem(id, number.to_string()));
    }
    assert_eq!(workspace.environments[0].problems.len(), MAX_PROBLEMS);

    workspace.apply(Action::Server(ServerAction::Started(
        id,
        Err("no".to_owned()),
    )));
    workspace.apply(Action::Server(ServerAction::Start(id)));
    assert_eq!(workspace.environments[0].problems, [] as [String; 0]);
}

#[test]
fn a_problem_is_listed_once_and_the_limit_counts_those_listed_now() {
    let mut workspace = workspace(&["/a"]);
    let id = workspace.environments[0].id;
    workspace.apply(Action::Server(ServerAction::Start(id)));
    let report = |text: &str| Action::ServerProblem(id, text.to_owned());
    assert!(workspace.changes_the_window(&report("a")));
    workspace.apply(report("a"));
    // The same again is nothing new, so nothing is drawn for it.
    assert!(!workspace.changes_the_window(&report("a")));
    workspace.apply(report("a"));
    assert_eq!(workspace.environments[0].problems, ["a"]);

    for number in 1..MAX_PROBLEMS {
        workspace.apply(report(&number.to_string()));
    }
    // The oldest makes room for a new one.
    assert!(workspace.changes_the_window(&report("b")));
    workspace.apply(report("b"));
    let problems = &workspace.environments[0].problems;
    assert_eq!(problems.len(), MAX_PROBLEMS);
    assert!(!problems.contains(&"a".to_owned()));
    assert_eq!(problems.last().map(String::as_str), Some("b"));

    workspace.apply(Action::Dismiss(Dismiss::Problems(id)));
    assert!(workspace.changes_the_window(&report("a")));
    workspace.apply(report("a"));
    workspace.apply(report("b"));
    assert_eq!(workspace.environments[0].problems, ["a", "b"]);
}

fn hands_off(effects: &[Effect]) -> bool {
    let hand_off = |e: &Effect| {
        matches!(
            e,
            Effect::Background(BackgroundEffect::AppUpdate(UpdateEffect::HandOff))
        )
    };
    effects.iter().any(hand_off)
}

/// An app with a downloaded update and an edit that is not written yet, after the user agreed to
/// the restart.
fn agreed_to_update() -> (Workspace, Vec<Effect>) {
    let mut workspace = workspace(&["/a"]);
    workspace.apply(Action::Edit(Edit::AddFolder(None)));
    workspace.update.install = Some(Install::Itself);
    workspace.update.step = Step::Ready(Release {
        version: "999.0.0".to_owned(),
        notes: None,
    });
    let effects = workspace.apply(Action::AppUpdate(UpdateAction::Install));
    (workspace, effects)
}

#[test]
fn unsaved_edits_are_written_before_the_installer_starts() {
    let (mut workspace, effects) = agreed_to_update();
    assert!(!hands_off(&effects), "{effects:?}");
    let written = effects.iter().find_map(|e| match e {
        Effect::Background(BackgroundEffect::File(FileEffect::Write { id, revision, .. })) => {
            Some((*id, *revision))
        }
        _ => None,
    });
    let (id, revision) = written.expect("a write");

    let effects = workspace.apply(Action::Save(SaveAction::Saved(id, revision, Ok(()))));
    assert!(hands_off(&effects), "{effects:?}");
    assert!(
        !effects
            .iter()
            .any(|e| matches!(e, Effect::Window(WindowEffect::Quit)))
    );

    let handed = UpdateAction::HandedOff(Ok(false));
    let effects = workspace.apply(Action::AppUpdate(handed));
    assert!(
        matches!(effects[..], [Effect::Window(WindowEffect::Quit)]),
        "{effects:?}"
    );
}

#[test]
fn an_app_that_is_not_to_quit_after_all_keeps_the_update_for_later() {
    let (mut workspace, _) = agreed_to_update();
    workspace.apply(Action::Save(SaveAction::CancelQuit));
    assert!(matches!(workspace.update.step, Step::Ready(_)));
}

#[test]
fn the_first_check_waits_for_the_report_of_a_version_that_was_put_back() {
    let mut workspace = Workspace::default();
    workspace.update.install = Some(Install::Itself);
    let check = |e: &Effect| {
        matches!(
            e,
            Effect::Background(BackgroundEffect::AppUpdate(UpdateEffect::Check { .. }))
        )
    };

    let effects = workspace.apply(Action::AppUpdate(UpdateAction::Launched));
    assert!(!effects.iter().any(check), "{effects:?}");

    let restored = UpdateAction::Restored(Some("put back".to_owned()));
    let effects = workspace.apply(Action::AppUpdate(restored));
    assert!(effects.iter().any(check), "{effects:?}");
    assert_eq!(workspace.messages, ["put back"]);
}

#[expect(clippy::expect_used, reason = "a test helper fails the test")]
fn search_of(effects: &[Effect]) -> Job {
    let search = effects.iter().find_map(|e| match e {
        Effect::Background(BackgroundEffect::File(FileEffect::Job(Job::FindMockoon {
            folder,
            asked,
            search,
        }))) => Some(Job::FindMockoon {
            folder: folder.clone(),
            asked: *asked,
            search: *search,
        }),
        _ => None,
    });
    search.expect("a search")
}

/// What `search` finds: nothing.
#[expect(clippy::panic, reason = "a test helper fails the test")]
fn nothing_found(search: &Job) -> Action {
    let &Job::FindMockoon { asked, search, .. } = search else {
        panic!("not a search");
    };
    let report = Report::Mockoon {
        candidates: Vec::new(),
        asked,
        search,
    };
    Action::Library(LibraryAction::Done(report))
}

#[test]
fn a_late_search_for_mockoon_does_not_touch_a_newer_one() {
    let mut workspace = Workspace::default();
    workspace.apply(Action::Launch(Vec::new()));
    let effects = workspace.apply(Action::ListRead {
        remembered: remembered(Vec::new()),
        problem: None,
        writable: true,
    });
    let first_start = search_of(&effects);
    let find = || Action::Library(LibraryAction::FindMockoon(None));
    let asked = search_of(&workspace.apply(find()));

    workspace.apply(nothing_found(&first_start));
    assert!(workspace.offer.as_ref().is_some_and(|o| o.searching));

    // As after "Choose folder…" while a search runs.
    let chosen = search_of(&workspace.apply(find()));
    workspace.apply(nothing_found(&asked));
    assert!(workspace.offer.as_ref().is_some_and(|o| o.searching));

    workspace.apply(nothing_found(&chosen));
    assert!(workspace.offer.as_ref().is_some_and(|o| !o.searching));
}

#[test]
fn closing_without_saving_takes_back_the_queued_writes() {
    let mut workspace = workspace(&["/a"]);
    let id = workspace.environments[0].id;
    let effects = workspace.apply(Action::Save(SaveAction::Discard(id)));
    assert!(
        matches!(
            effects[..],
            [Effect::Background(BackgroundEffect::Abandon(left)), ..] if left == id
        ),
        "{effects:?}"
    );
}

#[expect(clippy::expect_used, reason = "a test helper fails the test")]
fn shop_on(port: u16) -> Box<Opened> {
    let json = format!(r#"{{"lastMigration":33,"name":"Shop","port":{port}}}"#);
    Box::new(Environment::parse(&json).expect("an Environment"))
}

fn set_port(workspace: &mut Workspace, port: u16) {
    workspace.apply(Action::Edit(Edit::Setting(Setting::Port(port))));
}

#[test]
fn a_restart_is_needed_only_while_the_server_listens_differently() {
    let mut workspace = workspace(&["/a"]);
    let id = workspace.environments[0].id;
    workspace.apply(Action::Server(ServerAction::Start(id)));
    workspace.apply(Action::Server(ServerAction::Started(id, Ok(3000))));

    set_port(&mut workspace, 3001);
    assert!(workspace.environments[0].needs_restart);
    set_port(&mut workspace, 3000);
    assert!(!workspace.environments[0].needs_restart);

    let mut settings = workspace.settings.clone();
    settings.random_latency = true;
    workspace.apply(Action::Prefer(Box::new(settings.clone())));
    assert!(workspace.environments[0].needs_restart);
    settings.random_latency = false;
    workspace.apply(Action::Prefer(Box::new(settings)));
    assert!(!workspace.environments[0].needs_restart);
}

#[test]
fn what_asked_for_a_restart_stays_until_the_restart_is_over() {
    let mut workspace = workspace(&["/a"]);
    let id = workspace.environments[0].id;
    workspace.apply(Action::Server(ServerAction::Start(id)));
    workspace.apply(Action::Server(ServerAction::Started(id, Ok(3000))));
    set_port(&mut workspace, 3001);

    workspace.apply(Action::Server(ServerAction::Restart(id)));
    assert!(workspace.environments[0].needs_restart);
    workspace.apply(Action::Server(ServerAction::Started(id, Ok(3001))));
    assert!(!workspace.environments[0].needs_restart);
}

#[test]
fn a_file_changed_while_its_server_starts_asks_for_a_restart() {
    let mut workspace = workspace(&["/a"]);
    let id = workspace.environments[0].id;
    workspace.apply(Action::Server(ServerAction::Start(id)));
    let changed = OnDisk::Changed((1, 1), Ok(shop_on(3001)));
    workspace.apply(Action::Disk(id, DiskAction::Found(changed)));
    workspace.apply(Action::Server(ServerAction::Started(id, Ok(3000))));
    assert!(workspace.environments[0].needs_restart);
}

#[test]
fn a_change_found_after_watching_was_turned_off_is_left_for_the_next_save() {
    let mut workspace = workspace(&["/a"]);
    let id = workspace.environments[0].id;
    let settings = Settings {
        watch: WatchMode::Off,
        ..Settings::default()
    };
    workspace.apply(Action::Prefer(Box::new(settings)));
    let port = |workspace: &Workspace| {
        let document = workspace.environments[0].document();
        document.map(|document| document.environment.port)
    };
    let before = port(&workspace);
    let changed = || OnDisk::Changed((1, 1), Ok(shop_on(3001)));

    workspace.apply(Action::Disk(id, DiskAction::Found(changed())));
    assert_eq!(port(&workspace), before);
    assert!(workspace.environments[0].disk.is_none());

    workspace.apply(Action::Edit(Edit::Setting(Setting::Name("Mine".into()))));
    workspace.apply(Action::Disk(id, DiskAction::Found(changed())));
    assert!(workspace.environments[0].disk.is_some());
}

#[test]
fn environments_with_the_same_uuid_are_remembered_apart() {
    let json = r#"{"lastMigration":33,"name":"Shop","uuid":"22222222-2222-4222-8222-222222222222","port":3000,"routes":[
        {"uuid":"r1","type":"http","method":"get","endpoint":"a","responses":[]}],
        "rootChildren":[{"type":"route","uuid":"r1"}]}"#;
    let mut workspace = workspace(&[]);
    workspace.apply(Action::Open(paths(&["/a", "/b"])));
    let ids: Vec<EnvironmentId> = workspace.environments.iter().map(|e| e.id).collect();
    for &id in &ids {
        let opened = Environment::parse_or_repair(json).expect("an Environment");
        workspace.apply(Action::Loaded(id, Ok(Box::new(opened))));
    }
    workspace.apply(Action::Select(ids[0]));
    let route = "r1".to_owned();

    let effects = workspace.apply(Action::Edit(Edit::ToggleRoute(route.clone())));
    let list = effects.iter().find_map(|e| match e {
        Effect::Background(BackgroundEffect::File(FileEffect::SaveList(remembered))) => {
            Some(remembered)
        }
        _ => None,
    });
    let list = list.expect("the list is saved");
    let same = workspace.environments.iter();
    let uuids: Vec<&str> = same
        .filter_map(|e| Some(e.document()?.environment.uuid.as_str()))
        .collect();
    assert_eq!(uuids[0], uuids[1], "the two files share their UUID");
    let off = list.disabled_routes.values().flatten();
    assert_eq!(off.collect::<Vec<_>>(), [&route]);
}

#[test]
fn a_change_on_disk_during_the_load_is_looked_at_again() {
    let mut workspace = workspace(&[]);
    let effects = workspace.apply(Action::Open(paths(&["/a"])));
    let id = workspace.environments[0].id;
    assert!(matches!(
        effects[..],
        [Effect::Background(BackgroundEffect::Load(..)), ..]
    ));

    let changed = OnDisk::Changed((1, 1), Ok(shop_on(3001)));
    workspace.apply(Action::Disk(id, DiskAction::Found(changed)));
    let effects = workspace.apply(Action::Loaded(id, Ok(shop_on(3000))));
    assert!(
        effects.iter().any(|e| matches!(
            e,
            Effect::Background(BackgroundEffect::File(FileEffect::Check(checked, _)))
                if *checked == id
        )),
        "{effects:?}"
    );
}

#[expect(clippy::panic, reason = "a test helper fails the test")]
fn give_up(effects: Vec<Effect>) -> Action {
    let found = effects.into_iter().find_map(|effect| match effect {
        Effect::Background(BackgroundEffect::Later(_, action)) => match *action {
            Action::Library(LibraryAction::Queue(ImportStep::GiveUp(_))) => Some(*action),
            _ => None,
        },
        _ => None,
    });
    found.unwrap_or_else(|| panic!("no time limit"))
}

#[test]
fn an_import_that_never_reports_holds_up_the_queue_only_for_a_while() {
    let mut workspace = Workspace::default();
    let step = |step| Action::Library(LibraryAction::Queue(step));
    let asks = |effects: &[Effect], about: &str| {
        effects
            .iter()
            .any(|e| matches!(e, Effect::Window(WindowEffect::AskDestination(s)) if s == about))
    };
    let effects = workspace.apply(step(ImportStep::Ask("/a.yaml".to_owned())));
    assert!(asks(&effects, "/a.yaml"), "{effects:?}");
    workspace.apply(step(ImportStep::Ask("/b.yaml".to_owned())));

    let into = Some(PathBuf::from("/x.json"));
    let effects = workspace.apply(step(ImportStep::Answered(into.clone())));
    assert!(!asks(&effects, "/b.yaml"), "{effects:?}");

    let effects = workspace.apply(give_up(effects));
    assert!(asks(&effects, "/b.yaml"), "{effects:?}");
    // The first may still write its file, which is therefore not given to the second.
    let effects = workspace.apply(step(ImportStep::Answered(into)));
    assert!(
        !effects.iter().any(|e| matches!(
            e,
            Effect::Background(BackgroundEffect::File(FileEffect::Job(_)))
        )),
        "{effects:?}"
    );
    let message = workspace.messages.last().map(String::as_str);
    assert!(message.is_some_and(|m| m.contains("another import is still writing /x.json")));
}

#[test]
fn a_restart_that_takes_long_is_said_to_be_one() {
    let mut workspace = workspace(&["/a"]);
    let id = workspace.environments[0].id;
    workspace.apply(Action::Server(ServerAction::Start(id)));
    workspace.apply(Action::Server(ServerAction::Started(id, Ok(3000))));

    // What is to follow a restart after two seconds.
    let restart = |workspace: &mut Workspace| {
        let effects = workspace
            .apply(Action::Server(ServerAction::Restart(id)))
            .into_iter();
        let mut later = effects.filter_map(|effect| match effect {
            Effect::Background(BackgroundEffect::Later(delay, action)) => match *action {
                Action::Server(ServerAction::RestartSlow(of, starts)) if of == id => {
                    Some((delay.as_secs(), starts))
                }
                _ => None,
            },
            _ => None,
        });
        let (seconds, starts) = later.next().expect("a timer");
        assert_eq!(seconds, 2);
        starts
    };
    let slow = |workspace: &Workspace| match workspace.environments[0].server {
        Server::Restarting { slow, .. } => Some(slow),
        _ => None,
    };
    let first = restart(&mut workspace);
    assert_eq!(slow(&workspace), Some(false));
    workspace.apply(Action::Server(ServerAction::RestartSlow(id, first)));
    assert_eq!(slow(&workspace), Some(true));

    // One that is over is not.
    workspace.apply(Action::Server(ServerAction::Started(id, Ok(3000))));
    workspace.apply(Action::Server(ServerAction::RestartSlow(id, first)));
    assert_eq!(
        workspace.environments[0].server,
        Server::Running { port: 3000 }
    );

    // The next one has just begun when the two seconds of the first are over.
    let second = restart(&mut workspace);
    workspace.apply(Action::Server(ServerAction::RestartSlow(id, first)));
    assert_eq!(slow(&workspace), Some(false));
    workspace.apply(Action::Server(ServerAction::RestartSlow(id, second)));
    assert_eq!(slow(&workspace), Some(true));
}

#[test]
fn installing_the_command_says_how_it_went_and_nothing_after_a_cancel() {
    let mut workspace = workspace(&[]);
    let ask = || Action::Library(LibraryAction::InstallCli);
    let answer = |done| Action::Library(LibraryAction::Done(Report::CliInstalled(done)));
    assert!(workspace.apply(ask()).is_empty());
    let command = PathBuf::from("/Applications/Mockaw.app/Contents/Helpers/mockaw");
    workspace.app_command = Some(command.clone());
    let effects = workspace.apply(ask());
    assert!(matches!(
        &effects[..],
        [Effect::Background(BackgroundEffect::File(FileEffect::Job(Job::InstallCli(asked))))]
            if *asked == command
    ));

    let cancelled = workspace.apply(answer(Ok(None)));
    assert!(cancelled.is_empty() && workspace.note.is_none() && workspace.messages.is_empty());

    let effects = workspace.apply(answer(Ok(Some("done".to_owned()))));
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::Window(WindowEffect::Announce(words)) if words == "done"))
    );
    assert_eq!(
        workspace.note.as_ref().map(|n| n.words.as_str()),
        Some("done")
    );

    workspace.apply(answer(Err("refused".to_owned())));
    assert_eq!(workspace.messages, ["refused"]);
}

/// Does what the timers among `effects` are for, as if their time was over.
fn run_out(workspace: &mut Workspace, effects: Vec<Effect>) -> Vec<Effect> {
    let timers = effects.into_iter().filter_map(|effect| match effect {
        Effect::Background(BackgroundEffect::Later(_, action)) => Some(*action),
        _ => None,
    });
    timers.flat_map(|action| workspace.apply(action)).collect()
}

/// Whether the Mock Server of `id` is given the Environment as it is now.
fn updates(effects: &[Effect], id: EnvironmentId) -> bool {
    effects.iter().any(|e| {
        matches!(
            e,
            Effect::Background(BackgroundEffect::Server(of, ServerEffect::Update { .. }))
                if *of == id
        )
    })
}

#[test]
fn a_running_server_gets_an_edit_made_before_keep_mine() {
    let mut workspace = workspace(&["/a"]);
    let id = workspace.environments[0].id;
    workspace.apply(Action::Server(ServerAction::Start(id)));
    workspace.apply(Action::Server(ServerAction::Started(id, Ok(3000))));
    let edit = Edit::Setting(Setting::Name("Mine".to_owned()));
    let mut effects = workspace.apply(Action::Edit(edit));
    let changed = OnDisk::Changed((1, 1), Ok(shop_on(3000)));
    effects.extend(workspace.apply(Action::Disk(id, DiskAction::Found(changed))));
    effects.extend(workspace.apply(Action::Disk(id, DiskAction::KeepMine)));

    let after = run_out(&mut workspace, effects);

    assert!(updates(&after, id), "{after:?}");
}

/// Presses "Keep mine" after the file of `id` was deleted.
fn keep_mine(workspace: &mut Workspace, id: EnvironmentId) -> Vec<Effect> {
    workspace.apply(Action::Disk(id, DiskAction::Found(OnDisk::Gone)));
    workspace.apply(Action::Disk(id, DiskAction::KeepMine))
}

#[test]
fn a_running_server_gets_an_edit_that_was_written_early_before_keep_mine() {
    let mut workspace = workspace(&["/a"]);
    let id = workspace.environments[0].id;
    workspace.apply(Action::Server(ServerAction::Start(id)));
    workspace.apply(Action::Server(ServerAction::Started(id, Ok(3000))));
    let edit = Edit::Setting(Setting::Name("Mine".to_owned()));
    let mut effects = workspace.apply(Action::Edit(edit));
    // The user asks to quit, which writes the edit at once, and then does not want to.
    workspace.apply(Action::Save(SaveAction::Quit));
    workspace.apply(Action::Save(SaveAction::CancelQuit));
    workspace.apply(Action::Save(SaveAction::Saved(id, 1, Ok(()))));
    assert!(!workspace.environments[0].save.dirty());

    let kept = keep_mine(&mut workspace, id);
    let at_once = updates(&kept, id);
    effects.extend(kept);
    let later = run_out(&mut workspace, effects);

    assert!(at_once != updates(&later, id), "once: {later:?}");
}

#[test]
fn keep_mine_does_not_update_a_server_that_has_every_edit() {
    let mut workspace = workspace(&[]);
    workspace.apply(Action::Create(PathBuf::from("/new")));
    let id = workspace.environments[0].id;
    workspace.apply(Action::Save(SaveAction::Saved(id, 1, Ok(()))));
    workspace.apply(Action::Server(ServerAction::Start(id)));
    workspace.apply(Action::Server(ServerAction::Started(id, Ok(3000))));

    for written in [2, 3] {
        let effects = keep_mine(&mut workspace, id);
        assert!(!updates(&effects, id), "{effects:?}");
        workspace.apply(Action::Save(SaveAction::Saved(id, written, Ok(()))));
        assert!(!workspace.environments[0].save.dirty());
    }
}

#[test]
fn keep_mine_writes_also_what_was_saved_before() {
    let mut workspace = workspace(&["/a"]);
    let id = workspace.environments[0].id;
    let settings = Settings {
        watch: WatchMode::Ask,
        ..Settings::default()
    };
    workspace.apply(Action::Prefer(Box::new(settings)));
    let changed = OnDisk::Changed((1, 1), Ok(shop_on(3001)));
    workspace.apply(Action::Disk(id, DiskAction::Found(changed)));

    let effects = workspace.apply(Action::Disk(id, DiskAction::KeepMine));

    let port = effects.iter().find_map(|e| match e {
        Effect::Background(BackgroundEffect::File(FileEffect::Write { environment, .. })) => {
            Some(environment.port)
        }
        _ => None,
    });
    assert_eq!(port, Some(3000), "{effects:?}");
}

const FOLDER: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const INSIDE: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
const ROUTE: &str = "cccccccc-cccc-4ccc-8ccc-cccccccccccc";
/// What a specification has more.
const FOUND: &str = "dddddddd-dddd-4ddd-8ddd-dddddddddddd";

/// An Environment with a Folder that holds a Route, and behind it another Route.
/// The UUIDs of Responses, without the last digit.
const RESPONSE: &str = "44444444-4444-4444-8444-44444444444";

#[expect(clippy::expect_used, reason = "a test helper fails the test")]
fn with_folder() -> Box<Opened> {
    let json = format!(
        r#"{{"lastMigration":33,"name":"Shop","port":3000,
        "folders":[{{"uuid":"{FOLDER}","name":"F","children":[{{"type":"route","uuid":"{INSIDE}"}}]}}],
        "routes":[
            {{"uuid":"{INSIDE}","type":"http","method":"get","endpoint":"a",
                "responses":[{{"uuid":"{RESPONSE}1","default":true}}]}},
            {{"uuid":"{ROUTE}","type":"http","method":"get","endpoint":"a",
                "responses":[{{"uuid":"{RESPONSE}2","default":true}}]}}],
        "rootChildren":[{{"type":"folder","uuid":"{FOLDER}"}},{{"type":"route","uuid":"{ROUTE}"}}]}}"#
    );
    Box::new(Environment::parse_or_repair(&json).expect("an Environment"))
}

/// Two Environments whose Mock Servers run, and the Transactions of the first. It is selected and
/// shows its second Route; its Folder is closed.
fn two_running() -> (Workspace, Arc<Transactions>) {
    let mut workspace = workspace(&["/a", "/b"]);
    let ids: Vec<EnvironmentId> = workspace.environments.iter().map(|e| e.id).collect();
    let mut kept = Vec::new();
    for id in ids {
        workspace.apply(Action::Loaded(id, Ok(with_folder())));
        for effect in workspace.apply(Action::Server(ServerAction::Start(id))) {
            if let Effect::Background(BackgroundEffect::Server(_, start)) = effect
                && let ServerEffect::Start { transactions, .. } = start
            {
                kept.push(transactions);
            }
        }
        workspace.apply(Action::Server(ServerAction::Started(id, Ok(3000))));
    }
    workspace.apply(Action::SelectRoute(ROUTE.to_owned()));
    workspace.apply(Action::ToggleFolder(FOLDER.to_owned()));
    (workspace, kept.swap_remove(0))
}

/// Has a Mock Server answer a request that no Route takes.
#[expect(clippy::expect_used, reason = "a test helper fails the test")]
fn ask(transactions: &Arc<Transactions>) {
    let mut environment = with_folder().environment;
    environment.port = 0;
    let options = Options::default();
    let runtime = tokio::runtime::Runtime::new().expect("a runtime");
    let start = MockServer::start_with(environment, options, |_| {}, Arc::clone(transactions));
    let server = runtime.block_on(start).expect("a Mock Server");
    let address = ("127.0.0.1", server.address().port());
    let mut stream = TcpStream::connect(address).expect("a connection");
    let request = b"GET /nobody HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n";
    stream.write_all(request).expect("a request");
    stream.read_to_end(&mut Vec::new()).expect("an answer");
}

/// Shows what a specification with one Route more would add to the Environment at `index`.
#[expect(clippy::expect_used, reason = "a test helper fails the test")]
fn preview_reimport(workspace: &mut Workspace, index: usize) -> Action {
    let id = workspace.environments[index].id;
    let ask = LibraryAction::Reimport(id, "spec".to_owned());
    let effects = workspace.apply(Action::Library(ask));
    let number = effects.iter().find_map(|e| match e {
        Effect::Background(BackgroundEffect::File(FileEffect::Job(Job::Reimport {
            number,
            ..
        }))) => Some(*number),
        _ => None,
    });
    let number = number.expect("a job");
    let mut environment = with_folder().environment;
    "new".clone_into(&mut environment.routes[1].endpoint);
    FOUND.clone_into(&mut environment.routes[1].uuid);
    let found = Ok(Box::new(OpenedFile {
        environment,
        specification: true,
        text: String::new(),
        left_out: vec!["a status code".to_owned()],
        repairs: Vec::new(),
    }));
    let report = Report::Reimport { number, found };
    workspace.apply(Action::Library(LibraryAction::Done(report)));
    Action::Library(LibraryAction::ApplyReimport)
}

/// A change: its name, which Environment it changes, what makes it after what has to come before,
/// and what has to follow: a save of the Environment File, one of what is remembered, and an update
/// of the Mock Server at once.
type Change = (
    &'static str,
    usize,
    fn(&mut Workspace, &Arc<Transactions>) -> Action,
    [bool; 3],
);

const CHANGES: [Change; 20] = [
    (
        "a setting",
        0,
        |_, _| Action::Edit(Edit::Setting(Setting::Name("New".to_owned()))),
        [true, false, false],
    ),
    (
        "a setting that stays as it is",
        0,
        |_, _| Action::Edit(Edit::Setting(Setting::Name("Shop".to_owned()))),
        [false, false, false],
    ),
    (
        "a new Route",
        0,
        |_, _| Action::Edit(Edit::AddRoute(RouteType::Http, None)),
        [true, true, false],
    ),
    (
        "a new Folder at the root",
        0,
        |_, _| Action::Edit(Edit::AddFolder(None)),
        [true, false, false],
    ),
    ("a path typed", 0, |_, _| typed("b"), [true, false, false]),
    (
        "a prefix typed",
        0,
        |_, _| Action::Edit(Edit::Setting(Setting::Prefix("b".to_owned()))),
        [true, false, false],
    ),
    (
        "a new Folder in a closed one, which opens",
        0,
        |_, _| Action::Edit(Edit::AddFolder(Some(FOLDER.to_owned()))),
        [true, true, false],
    ),
    (
        "a Route moved into a closed Folder, which opens",
        0,
        |_, _| Action::Edit(Edit::MoveIn(ROUTE.to_owned())),
        [true, true, false],
    ),
    (
        "a Route deleted that has a tab",
        0,
        |_, _| Action::Edit(Edit::Delete(ROUTE.to_owned())),
        [true, true, false],
    ),
    (
        "a Route deleted that has none",
        0,
        |_, _| Action::Edit(Edit::Delete(INSIDE.to_owned())),
        [true, false, false],
    ),
    (
        "a Route switched off",
        0,
        |_, _| Action::Edit(Edit::ToggleRoute(ROUTE.to_owned())),
        [false, true, true],
    ),
    (
        "the Routes of a Folder switched off",
        0,
        |_, _| Action::Edit(Edit::ToggleRoutesIn(FOLDER.to_owned())),
        [false, true, true],
    ),
    (
        "a Route copied into another Environment",
        1,
        |workspace, _| Action::CopyRoute(workspace.environments[1].id),
        [true, true, false],
    ),
    (
        "a deleted Route put back",
        0,
        |workspace, _| {
            workspace.apply(Action::Edit(Edit::Delete(ROUTE.to_owned())));
            Action::Undo
        },
        [true, true, false],
    ),
    (
        "a reimport",
        0,
        |workspace, _| preview_reimport(workspace, 0),
        [true, false, true],
    ),
    (
        "a reimport from another view",
        0,
        |workspace, _| {
            workspace.apply(Action::Show(View::Logs));
            preview_reimport(workspace, 0)
        },
        [true, true, true],
    ),
    (
        "a reimport into another Environment",
        1,
        |workspace, _| preview_reimport(workspace, 1),
        [true, true, true],
    ),
    (
        "a reimport that a reload was faster than",
        0,
        |workspace, _| {
            let apply = preview_reimport(workspace, 0);
            let mut theirs = with_folder();
            "new".clone_into(&mut theirs.environment.routes[1].endpoint);
            let id = workspace.environments[0].id;
            let found = DiskAction::Found(OnDisk::Changed((1, 1), Ok(theirs)));
            workspace.apply(Action::Disk(id, found));
            workspace.apply(Action::Server(ServerAction::Started(id, Ok(3000))));
            apply
        },
        [false, false, false],
    ),
    (
        "a recorded request",
        0,
        |workspace, transactions| {
            workspace.apply(Action::Logs(LogsAction::Record(true)));
            ask(transactions);
            Action::Logs(LogsAction::Arrived(
                workspace.environments[0].id,
                Vec::new(),
            ))
        },
        [true, false, false],
    ),
    (
        "a Route made from a request",
        0,
        |workspace, transactions| {
            ask(transactions);
            workspace.apply(Action::Show(View::Logs));
            let row = workspace.environments[0].logs.rows[0].id.clone();
            workspace.apply(Action::Logs(LogsAction::Select(row)));
            Action::Logs(LogsAction::CreateRoute)
        },
        [true, true, false],
    ),
];

/// The Routes that are marked as duplicates.
fn marked(workspace: &Workspace, index: usize) -> Vec<&str> {
    let document = workspace.environments[index].document();
    let marks = document.into_iter().flat_map(|d| d.duplicates.keys());
    marks.map(String::as_str).collect()
}

fn typed(path: &str) -> Action {
    Action::Edit(Edit::Route(RouteField::Path(path.to_owned())))
}

#[test]
fn duplicates_are_found_once_typing_a_path_pauses() {
    let (mut workspace, _) = two_running();
    assert_eq!(marked(&workspace, 0), [ROUTE]);

    let first = workspace.apply(typed("ab"));
    let mut second = workspace.apply(typed("abc"));
    // What is typed next does not make them wait for ever, and does not find them either.
    let body = ResponseField::Body("b".to_owned());
    second.extend(workspace.apply(Action::Edit(Edit::Response(body))));
    let drawn = |w: &Workspace| w.environments[0].document().map(|d| d.version);
    let before = drawn(&workspace);
    run_out(&mut workspace, first);
    assert_eq!(
        marked(&workspace, 0),
        [ROUTE],
        "the timer of the first letter"
    );
    run_out(&mut workspace, second);
    assert_eq!(marked(&workspace, 0), [] as [&str; 0]);
    assert_ne!(drawn(&workspace), before, "the list is drawn again");

    let effects = workspace.apply(typed("a"));
    assert_eq!(marked(&workspace, 0), [] as [&str; 0]);
    run_out(&mut workspace, effects);
    assert_eq!(marked(&workspace, 0), [ROUTE]);
}

/// What changes the first Environment or its file.
type Act = fn(&mut Workspace, EnvironmentId);

/// What is done while the marks of a typed path still wait, and what is marked right after it.
const AT_ONCE: [(&str, Act, &[&str]); 7] = [
    (
        "a method",
        |workspace, _| {
            let method = RouteField::Method(Method::Post);
            workspace.apply(Action::Edit(Edit::Route(method)));
        },
        &[],
    ),
    (
        "a move",
        |workspace, _| {
            workspace.apply(typed("a"));
            let uuid = ROUTE.to_owned();
            workspace.apply(Action::Edit(Edit::Step { uuid, down: false }));
        },
        &[INSIDE],
    ),
    (
        "the earlier Route deleted",
        |workspace, _| {
            workspace.apply(typed("a"));
            workspace.apply(Action::Edit(Edit::Delete(INSIDE.to_owned())));
        },
        &[],
    ),
    (
        "a deletion undone",
        |workspace, _| {
            workspace.apply(typed("a"));
            workspace.apply(Action::Edit(Edit::Delete(INSIDE.to_owned())));
            workspace.apply(Action::Undo);
        },
        &[ROUTE],
    ),
    (
        "a reimport",
        |workspace, _| {
            let apply = preview_reimport(workspace, 0);
            workspace.apply(apply);
        },
        &[],
    ),
    (
        "their version taken",
        |workspace, id| {
            let mut theirs = with_folder();
            "theirs".clone_into(&mut theirs.environment.name);
            let found = DiskAction::Found(OnDisk::Changed((1, 1), Ok(theirs)));
            workspace.apply(Action::Disk(id, found));
            workspace.apply(Action::Disk(id, DiskAction::TakeTheirs));
        },
        &[ROUTE],
    ),
    (
        // The timer does nothing any more then.
        "the edit written early, and then kept",
        |workspace, id| {
            workspace.apply(Action::Save(SaveAction::Flush));
            let save = &workspace.environments[0].save;
            assert!(save.dirty());
            workspace.apply(Action::Save(SaveAction::Saved(id, 1, Ok(()))));
            keep_mine(workspace, id);
        },
        &[],
    ),
];

#[test]
fn what_is_not_typed_finds_the_duplicates_at_once() {
    for (name, act, expected) in AT_ONCE {
        let (mut workspace, _) = two_running();
        let id = workspace.environments[0].id;
        let waiting = workspace.apply(typed("other"));
        assert_eq!(marked(&workspace, 0), [ROUTE], "{name}");
        act(&mut workspace, id);
        assert_eq!(marked(&workspace, 0), expected, "{name}");
        // The timer that still runs changes nothing.
        run_out(&mut workspace, waiting);
        assert_eq!(marked(&workspace, 0), expected, "{name}");
    }

    let (mut workspace, _) = two_running();
    let waiting = workspace.apply(typed("other"));
    let id = workspace.environments[0].id;
    workspace.apply(Action::Save(SaveAction::Discard(id)));
    run_out(&mut workspace, waiting);
    assert_eq!(marked(&workspace, 0), [ROUTE], "the other Environment");
}

/// What quitting now would save to be remembered.
#[expect(clippy::expect_used, reason = "a test helper fails the test")]
fn on_quitting(workspace: &mut Workspace) -> Remembered {
    let effects = workspace.apply(Action::Save(SaveAction::Flush));
    list_of(&effects).expect("a list").clone()
}

/// What a new start shows of `workspace`, from its files and what is remembered.
fn started_again(workspace: &Workspace, remembered: Remembered) -> Workspace {
    let mut again = Workspace::default();
    again.apply(Action::ListRead {
        remembered,
        problem: None,
        writable: true,
    });
    let ids: Vec<EnvironmentId> = again.environments.iter().map(|e| e.id).collect();
    for (id, entry) in ids.into_iter().zip(&workspace.environments) {
        if let Some(document) = entry.document() {
            let opened = Opened {
                environment: document.environment.clone(),
                ..*with_folder()
            };
            again.apply(Action::Loaded(id, Ok(Box::new(opened))));
        }
    }
    again
}

#[test]
fn what_has_to_follow_a_change_follows_every_change() {
    for (name, index, prepare, expected) in CHANGES {
        let (mut workspace, transactions) = two_running();
        let action = prepare(&mut workspace, &transactions);
        let before = on_quitting(&mut workspace);
        let drawn = workspace.environments[index].document().map(|d| d.version);
        let effects = workspace.apply(action);

        let changed = workspace.environments[index].id;
        let due = effects.iter().any(|e| {
            matches!(
                e,
                Effect::Background(BackgroundEffect::Later(_, action))
                    if matches!(**action, Action::Save(SaveAction::Due(id, _)) if id == changed)
            )
        });
        let list = list_of(&effects).cloned();
        let at_once = updates(&effects, changed);
        assert_eq!([due, list.is_some(), at_once], expected, "{name}");
        if name.starts_with("a reimport") {
            // Also by one that has nothing new any more.
            let left_out = &workspace.environments[index].left_out;
            assert_eq!(left_out, &["a status code"], "{name}");
        }
        // The Routes view draws its rows again only for another version.
        let now = workspace.environments[index].document().map(|d| d.version);
        assert_eq!(now != drawn, due || at_once, "{name}");

        // Content that waits to be saved gets to the Mock Server together with the save.
        let later = run_out(&mut workspace, effects);
        assert_eq!(updates(&later, changed), due, "{name}");

        let after = on_quitting(&mut workspace);
        assert_eq!(list.as_ref().unwrap_or(&before), &after, "{name}");
        assert_eq!(list.is_some(), before != after, "{name}");

        let again = started_again(&workspace, after);
        for (now, then) in workspace.environments.iter().zip(&again.environments) {
            let listed = |d: &Document| (d.rows.clone(), d.duplicates.clone());
            assert_eq!(
                now.document().map(listed),
                then.document().map(listed),
                "{name}"
            );
        }
    }
}

#[test]
fn a_folder_is_remembered_only_if_it_opens_or_closes() {
    let (mut workspace, _) = two_running();
    workspace.apply(Action::SelectRoute(INSIDE.to_owned()));
    let closed = |effects: &[Effect]| list_of(effects).map(|r| r.collapsed_folders.len());
    let toggle = || Action::ToggleFolder(FOLDER.to_owned());
    assert_eq!(closed(&workspace.apply(toggle())), Some(1));
    // The Route is shown already: only its Folder opens.
    let effects = workspace.apply(Action::SelectRoute(INSIDE.to_owned()));
    assert_eq!(closed(&effects), Some(0), "{effects:?}");

    // With a filter all Folders are open.
    workspace.apply(Action::Filter("a".to_owned()));
    let effects = workspace.apply(toggle());
    assert!(effects.is_empty(), "{effects:?}");
}

#[test]
fn a_folder_that_a_moved_route_opens_is_remembered() {
    let (mut workspace, _) = two_running();
    let effects = workspace.apply(Action::Edit(Edit::MoveIn(ROUTE.to_owned())));
    let remembered = list_of(&effects).expect("the list is saved");
    assert!(remembered.collapsed_folders.is_empty(), "{effects:?}");
}

fn record(workspace: &mut Workspace, on: bool) -> Vec<Effect> {
    workspace.apply(Action::Logs(LogsAction::Record(on)))
}

/// A workspace with one Environment, whose Mock Server was asked to stop and still does.
fn stopping() -> (Workspace, EnvironmentId) {
    let mut workspace = workspace(&["/a"]);
    let id = workspace.environments[0].id;
    workspace.apply(Action::Server(ServerAction::Start(id)));
    workspace.apply(Action::Server(ServerAction::Started(id, Ok(3000))));
    workspace.apply(Action::Server(ServerAction::Stop(id)));
    assert_eq!(workspace.environments[0].server, Server::Stopping);
    (workspace, id)
}

fn starts(effects: &[Effect]) -> bool {
    effects.iter().any(|effect| {
        matches!(
            effect,
            Effect::Background(BackgroundEffect::Server(_, ServerEffect::Start { .. }))
        )
    })
}

#[test]
fn recording_switched_on_while_the_server_stops_starts_it_again() {
    let (mut workspace, id) = stopping();
    assert!(!starts(&record(&mut workspace, true)));
    assert_eq!(workspace.environments[0].server, Server::Stopping);

    let effects = workspace.apply(Action::Server(ServerAction::Stopped(id)));
    assert!(starts(&effects), "{effects:?}");
    assert_eq!(workspace.environments[0].server, Server::Starting);
    workspace.apply(Action::Server(ServerAction::Started(id, Ok(3000))));
    assert!(workspace.environments[0].logs.recording);

    // The next stop is one again.
    workspace.apply(Action::Server(ServerAction::Stop(id)));
    let effects = workspace.apply(Action::Server(ServerAction::Stopped(id)));
    assert!(!starts(&effects), "{effects:?}");
    assert_eq!(workspace.environments[0].server, Server::Stopped);
}

#[test]
fn recording_switched_off_or_an_environment_closed_before_the_stop_is_over_starts_nothing() {
    let (mut workspace, id) = stopping();
    record(&mut workspace, true);
    record(&mut workspace, false);
    let effects = workspace.apply(Action::Server(ServerAction::Stopped(id)));
    assert!(!starts(&effects), "{effects:?}");
    assert_eq!(workspace.environments[0].server, Server::Stopped);

    let (mut workspace, id) = stopping();
    record(&mut workspace, true);
    workspace.apply(Action::Save(SaveAction::Close(id)));
    let effects = workspace.apply(Action::Server(ServerAction::Stopped(id)));
    assert!(effects.is_empty(), "{effects:?}");
}

#[test]
fn recording_goes_off_when_the_start_it_asked_for_fails() {
    let failed = || Err("port 3000 is in use".to_owned());
    let (mut stops, id) = stopping();
    record(&mut stops, true);
    stops.apply(Action::Server(ServerAction::Stopped(id)));
    let mut stopped = workspace(&["/a"]);
    record(&mut stopped, true);

    for mut workspace in [stops, stopped] {
        let id = workspace.environments[0].id;
        assert_eq!(workspace.environments[0].server, Server::Starting);
        workspace.apply(Action::Server(ServerAction::Started(id, failed())));
        let entry = &workspace.environments[0];
        assert!(!entry.logs.recording);
        let reason = "port 3000 is in use".to_owned();
        assert_eq!(entry.server, Server::Failed(reason));
    }
}

/// A change of the settings, and whether the options of a start have it.
type Preference = (fn(&mut Settings), fn(&Options) -> bool);

#[expect(clippy::expect_used, reason = "a test helper fails the test")]
fn options_of_a_restart(workspace: &mut Workspace, id: EnvironmentId) -> Options {
    let effects = workspace.apply(Action::Server(ServerAction::Restart(id)));
    let options = effects.into_iter().find_map(|effect| match effect {
        Effect::Background(BackgroundEffect::Server(_, ServerEffect::Start { options, .. })) => {
            Some(*options)
        }
        _ => None,
    });
    workspace.apply(Action::Server(ServerAction::Started(id, Ok(3000))));
    options.expect("a start")
}

#[test]
fn what_a_server_reads_at_its_start_asks_for_a_restart_and_what_it_shares_does_not() {
    let at_the_start: [Preference; 5] = [
        (|s| s.faker_seed = Some(7), |o| o.faker_seed == Some(7)),
        (
            |s| s.env_vars_prefix = "SHOP_".to_owned(),
            |o| o.env_vars_prefix == "SHOP_",
        ),
        (|s| s.admin_api = true, |o| o.admin_api.is_some()),
        (|s| s.proxy_verify_tls = true, |o| o.proxy_verify_tls),
        (|s| s.random_latency = true, |o| o.random_latency),
    ];
    let shared: Preference = (|s| s.max_transactions = 7, |o| o.max_transactions == 7);
    let all = at_the_start.map(|preference| (preference, true));
    for (at, ((change, arrives), restarts)) in all.into_iter().chain([(shared, false)]).enumerate()
    {
        let mut workspace = workspace(&["/a"]);
        let id = workspace.environments[0].id;
        workspace.apply(Action::Server(ServerAction::Start(id)));
        workspace.apply(Action::Server(ServerAction::Started(id, Ok(3000))));
        assert!(!arrives(&options_of_a_restart(&mut workspace, id)), "{at}");

        let mut settings = workspace.settings.clone();
        change(&mut settings);
        workspace.apply(Action::Prefer(Box::new(settings)));
        assert_eq!(workspace.environments[0].needs_restart, restarts, "{at}");
        assert!(arrives(&options_of_a_restart(&mut workspace, id)), "{at}");
        assert!(!workspace.environments[0].needs_restart, "{at}");
    }
}

/// What is said of a Mock Server, its main control, what that does and why it is off.
type Shown = (
    &'static str,
    &'static str,
    Option<fn(&ServerAction) -> bool>,
    Option<&'static str>,
);

const START: fn(&ServerAction) -> bool = |a| matches!(a, ServerAction::Start(_));
const RESTART: fn(&ServerAction) -> bool = |a| matches!(a, ServerAction::Restart(_));
const STOP: fn(&ServerAction) -> bool = |a| matches!(a, ServerAction::Stop(_));

/// Each state of a Mock Server, and what is shown of it: as it was started, and in need of a
/// restart.
fn states() -> [(Server, Shown, Shown); 7] {
    let same = |server, shown: Shown| (server, shown, shown);
    let starting = Some("The Mock Server is starting.");
    let restarting = Some("The Mock Server is restarting.");
    let stopping = Some("The Mock Server is stopping.");
    let quick = Server::Restarting {
        port: 3000,
        slow: false,
    };
    let slow = Server::Restarting {
        port: 3000,
        slow: true,
    };
    [
        same(Server::Stopped, ("Stopped", "Start", Some(START), None)),
        same(Server::Starting, ("Starting", "Starting", None, starting)),
        (
            Server::Running { port: 3000 },
            ("Running", "Stop", Some(STOP), None),
            ("Needs restart", "Restart", Some(RESTART), None),
        ),
        (
            quick,
            ("Running", "Restarting", None, restarting),
            ("Needs restart", "Restarting", None, restarting),
        ),
        same(slow, ("Restarting", "Restarting", None, restarting)),
        same(Server::Stopping, ("Stopping", "Stopping", None, stopping)),
        same(
            Server::Failed("no".to_owned()),
            ("Did not start", "Start", Some(START), None),
        ),
    ]
}

#[test]
fn every_state_says_what_goes_on_and_what_its_control_does() {
    let mut workspace = workspace(&["/a"]);
    for (server, started, stale) in states() {
        for (needs_restart, (words, control, does, off)) in [(false, started), (true, stale)] {
            let entry = &mut workspace.environments[0];
            entry.server = server.clone();
            entry.needs_restart = needs_restart;
            let at = format!("{server:?}, needs a restart: {needs_restart}");
            assert_eq!(entry.status().words(), words, "{at}");
            let shown = entry.control().expect("a control");
            assert_eq!(shown.words(), control, "{at}");
            assert_eq!(shown.why_off().as_deref(), off, "{at}");
            let action = shown.ready().map(|press| press.action(entry.id));
            assert_eq!(action.is_some(), does.is_some(), "{at}");
            assert!(action.zip(does).is_none_or(|(a, is)| is(&a)), "{at}");
        }
    }

    workspace.environments[0].server = Server::Stopped;
    for (content, words) in [
        (Content::Loading, "Loading"),
        (Content::Failed("no".to_owned()), "Cannot open"),
    ] {
        let entry = &mut workspace.environments[0];
        entry.content = content;
        assert_eq!(entry.status().words(), words);
        assert!(entry.control().is_none());
        assert!(workspace.control_all().1.is_empty());
    }
}

#[test]
fn the_control_for_all_starts_or_restarts_before_it_stops() {
    let running = || (Server::Running { port: 3000 }, false);
    let stale = || (Server::Running { port: 3000 }, true);
    let cases = [
        (
            [(Server::Stopped, false), stale()],
            "Start",
            vec![START, RESTART],
        ),
        ([(Server::Stopped, false), running()], "Start", vec![START]),
        ([stale(), running()], "Restart", vec![RESTART]),
        ([running(), running()], "Stop", vec![STOP, STOP]),
        ([running(), (Server::Stopping, false)], "Stop", vec![STOP]),
        (
            [(Server::Starting, false), (Server::Stopping, false)],
            "Start",
            vec![],
        ),
        (
            [
                (Server::Starting, false),
                (
                    Server::Restarting {
                        port: 3000,
                        slow: false,
                    },
                    false,
                ),
            ],
            "Stop",
            vec![],
        ),
    ];
    for (servers, words, does) in cases {
        let at = format!("{servers:?}");
        let mut workspace = workspace(&["/a", "/b"]);
        for (entry, (server, stale)) in workspace.environments.iter_mut().zip(servers) {
            entry.server = server;
            entry.needs_restart = stale;
        }
        let (press, actions) = workspace.control_all();
        assert_eq!(press.words(), words, "{at}");
        assert_eq!(actions.len(), does.len(), "{at}");
        assert!(actions.iter().zip(does).all(|(a, is)| is(a)), "{at}");
    }
}
