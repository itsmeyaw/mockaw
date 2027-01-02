//! Everything that blocks or needs tokio: files and Mock Servers. One thread owns one runtime, and
//! results go back as [`Action`]s.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime};
use std::{io, mem};

use mockaw_core::Environment;
use mockaw_server::{Event, MAX_TRANSACTIONS, MockServer, STOP_LIMIT, WebSocketConnection};
use tokio::runtime::{Builder, Handle};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::task::{spawn, spawn_blocking};
use tokio::time::sleep;

use crate::files::Files;
use crate::state::{
    Action, BackgroundEffect, DiskAction, EnvironmentId, FileEffect, Job, LibraryAction,
    LogsAction, MAX_PROBLEMS, Problem, Report, SaveAction, ServerAction, ServerEffect, SocketEntry,
    SocketEvent,
};
use crate::update::{Source, Updates};
use crate::watch::{self, Watching};
use crate::{jobs, store};

/// What arrived is told of at most this often, so that many requests do not flood the window.
const ARRIVALS: Duration = Duration::from_millis(50);

/// Where the app finds what is on this computer.
#[derive(Clone, Debug, Default)]
pub struct Places {
    /// Where the app keeps its own files. `None` without a home folder.
    pub data: Option<PathBuf>,
    /// Where Mockoon keeps its settings.
    pub mockoon: Vec<PathBuf>,
    /// Where updates come from. `None` for a build that cannot check for them.
    pub update: Option<Source>,
}

/// Takes results to the window. Called from any thread, so it must not block.
type Deliver = Arc<dyn Fn(Action) + Send + Sync>;

pub(crate) struct Background {
    effects: Option<UnboundedSender<BackgroundEffect>>,
    thread: Option<JoinHandle<()>>,
}

impl Background {
    pub(crate) fn start(
        places: Places,
        watching: bool,
        deliver: impl Fn(Action) + Send + Sync + 'static,
    ) -> io::Result<Self> {
        // A few workers serve Mock Servers on one machine; the default is one for each core.
        let runtime = Builder::new_multi_thread()
            .worker_threads(4)
            .enable_all()
            .build()?;
        let (effects, received) = unbounded_channel();
        let deliver: Deliver = Arc::new(deliver);
        let thread = thread::Builder::new()
            .name("mockaw-background".to_owned())
            .spawn(move || {
                runtime.block_on(run(received, places, watching, deliver));
                // A URL that is still being read is not waited for. Writes are done by now.
                runtime.shutdown_timeout(Duration::from_secs(1));
            })?;
        Ok(Self {
            effects: Some(effects),
            thread: Some(thread),
        })
    }

    pub(crate) fn send(&self, effect: BackgroundEffect) -> Result<(), String> {
        let sent = self.effects.as_ref().map(|effects| effects.send(effect));
        match sent {
            Some(Ok(())) => Ok(()),
            _ => Err("The background task has ended. Restart Mockaw.".to_owned()),
        }
    }

    /// Waits for the work already sent, such as saving the list, then closes every Mock Server.
    pub(crate) fn close(&mut self) {
        drop(mem::take(&mut self.effects));
        if let Some(thread) = self.thread.take()
            && thread.join().is_err()
        {
            eprintln!("mockaw: the background thread failed");
        }
    }
}

impl Drop for Background {
    fn drop(&mut self) {
        self.close();
    }
}

async fn run(
    mut effects: UnboundedReceiver<BackgroundEffect>,
    places: Places,
    watching: bool,
    deliver: Deliver,
) {
    let files = Files::default();
    let (writes, received) = unbounded_channel();
    let writing = spawn(write(
        received,
        places.clone(),
        files.clone(),
        Arc::clone(&deliver),
    ));
    let (to_watcher, watched) = watch_files(&writes, watching, &deliver);
    let updates = Updates::new(places.update, places.data.clone());
    // Sends to the watcher, which ends only when told to below.
    let watch = |message| drop(to_watcher.send(message));
    let mut servers: HashMap<EnvironmentId, UnboundedSender<ServerEffect>> = HashMap::new();
    while let Some(effect) = effects.recv().await {
        match effect {
            // Awaited, so that the list is read before anything is written.
            BackgroundEffect::ReadList => deliver(read_list(places.data.clone()).await),
            // Not in the writer task: a URL can take a minute, and saves must not wait for it.
            BackgroundEffect::File(FileEffect::Job(job)) if job.waits() => {
                run_apart(job, &deliver);
            }
            BackgroundEffect::File(effect) => {
                let added = match &effect {
                    FileEffect::Write { id, path, .. } => {
                        Some(watch::Message::Add(*id, path.clone()))
                    }
                    _ => None,
                };
                send_to_writer(&writes, effect, &deliver);
                if let Some(added) = added {
                    watch(added);
                }
            }
            BackgroundEffect::Load(id, path) => {
                watch(watch::Message::Add(id, path.clone()));
                load(id, path, &files, &deliver);
            }
            // Here and not in the writer task, so that it overtakes the writes queued there.
            BackgroundEffect::Abandon(id) => files.abandon(id),
            BackgroundEffect::Forget(id, path) => {
                watch(watch::Message::Remove(id));
                files.forget(&path);
            }
            BackgroundEffect::Watching(enabled) => watch(watch::Message::Enable(enabled)),
            BackgroundEffect::Later(delay, action) => later(delay, *action, &deliver),
            BackgroundEffect::AppUpdate(effect) => updates.carry_out(effect, &deliver),
            BackgroundEffect::Server(id, effect) => {
                send_to_server(&mut servers, id, effect, &deliver);
            }
        }
    }
    watch(watch::Message::Stop);
    if watched.await.is_err() {
        deliver(Action::Failed("The watcher task failed".to_owned()));
    }
    // Everything that was sent gets written before the app ends.
    drop(writes);
    if writing.await.is_err() {
        deliver(Action::Failed("The writer task failed".to_owned()));
    }
}

async fn read_list(folder: Option<PathBuf>) -> Action {
    let read = spawn_blocking(move || store::read(folder.as_deref())).await;
    read.unwrap_or_else(|error| Action::Failed(error.to_string()))
}

/// Starts the task that watches the open files.
fn watch_files(
    writes: &UnboundedSender<FileEffect>,
    enabled: bool,
    deliver: &Deliver,
) -> (UnboundedSender<watch::Message>, tokio::task::JoinHandle<()>) {
    let (messages, received) = unbounded_channel();
    let deliver = Arc::clone(deliver);
    let report = move |action| deliver(action);
    let watching = Watching::new(messages.clone(), writes.clone(), enabled, report);
    (messages, spawn(watching.run(received)))
}

fn send_to_writer(writes: &UnboundedSender<FileEffect>, effect: FileEffect, deliver: &Deliver) {
    if writes.send(effect).is_err() {
        deliver(Action::Failed("The writer task failed".to_owned()));
    }
}

/// Runs a job that can take long, such as one that reads a specification.
fn run_apart(job: Job, deliver: &Deliver) {
    let deliver = Arc::clone(deliver);
    let into = match &job {
        Job::Import { into, .. } => Some(into.clone()),
        _ => None,
    };
    spawn(async move {
        let done = spawn_blocking(move || jobs::run(job, &[])).await;
        deliver(match (done, into) {
            (Ok(report), _) => Action::Library(LibraryAction::Done(report)),
            // Reported all the same, or the next import would wait for this one.
            (Err(error), Some(into)) => Action::Library(LibraryAction::Done(Report::Imported {
                into,
                result: Err(error.to_string()),
            })),
            (Err(error), None) => Action::Failed(error.to_string()),
        });
    });
}

fn later(delay: Duration, action: Action, deliver: &Deliver) {
    let deliver = Arc::clone(deliver);
    spawn(async move {
        sleep(delay).await;
        deliver(action);
    });
}

fn load(id: EnvironmentId, path: PathBuf, files: &Files, deliver: &Deliver) {
    let (files, deliver) = (files.clone(), Arc::clone(deliver));
    spawn(async move {
        let opened = spawn_blocking(move || files.load(&path)).await;
        deliver(match opened {
            Ok(Ok(Some(opened))) => Action::Loaded(id, Ok(Box::new(opened))),
            Ok(Ok(None)) => Action::Library(LibraryAction::Specification(id)),
            Ok(Err(reason)) => Action::Loaded(id, Err(reason)),
            Err(error) => Action::Loaded(id, Err(error.to_string())),
        });
    });
}

/// Reads and writes Environment Files, the files they answer with and the app's own files, one at a
/// time and in the order asked, so that a look at a file never sees half of the app's own write.
async fn write(
    mut writes: UnboundedReceiver<FileEffect>,
    places: Places,
    files: Files,
    deliver: Deliver,
) {
    while let Some(effect) = writes.recv().await {
        let (places, files) = (places.clone(), files.clone());
        let write = match &effect {
            FileEffect::Write { id, revision, .. } => Some((*id, *revision)),
            _ => None,
        };
        let done = spawn_blocking(move || file_work(effect, &places, &files)).await;
        match done {
            Ok(Some(action)) => deliver(action),
            Ok(None) => {}
            Err(error) => deliver(match write {
                // Or the Environment would wait for this write for ever.
                Some((id, revision)) => {
                    let problem = Problem::Failed(error.to_string());
                    Action::Save(SaveAction::Saved(id, revision, Err(problem)))
                }
                None => Action::Failed(error.to_string()),
            }),
        }
    }
}

fn file_work(effect: FileEffect, places: &Places, files: &Files) -> Option<Action> {
    let folder = places.data.as_deref();
    match effect {
        FileEffect::SaveList(remembered) => {
            let written = store::write(folder?, &remembered);
            written.err().map(Action::Failed)
        }
        FileEffect::SaveSettings(settings) => {
            let written = store::write_settings(folder?, &settings);
            written.err().map(Action::Failed)
        }
        FileEffect::Write {
            id,
            path,
            environment,
            revision,
            replace,
        } => {
            let written = files.save(id, &path, &environment, replace);
            (!files.abandoned(id)).then(|| Action::Save(SaveAction::Saved(id, revision, written)))
        }
        FileEffect::Check(id, path) => {
            let found = files.check(&path)?;
            Some(Action::Disk(id, DiskAction::Found(found)))
        }
        FileEffect::Known(path, stamp) => {
            files.expect(&path, stamp);
            None
        }
        FileEffect::WriteFile(path, bytes) => {
            let written = std::fs::write(&path, bytes);
            let failed = |error| format!("Cannot write {}: {error}", path.display());
            written.err().map(|error| Action::Failed(failed(error)))
        }
        FileEffect::Job(job) => {
            let report = jobs::run(job, &places.mockoon);
            Some(Action::Library(LibraryAction::Done(report)))
        }
    }
}

/// Each Environment has its own task, so that a slow one holds up nothing else.
fn send_to_server(
    servers: &mut HashMap<EnvironmentId, UnboundedSender<ServerEffect>>,
    id: EnvironmentId,
    effect: ServerEffect,
    deliver: &Deliver,
) {
    let new = || {
        let (commands, received) = unbounded_channel();
        spawn(serve(id, received, Arc::clone(deliver)));
        commands
    };
    let commands = servers.entry(id).or_insert_with(new);
    if let Err(returned) = commands.send(effect) {
        // The task failed: its server is gone with it. A new one takes over.
        let commands = new();
        if commands.send(returned.0).is_err() {
            deliver(Action::ServerProblem(
                id,
                "The server task failed".to_owned(),
            ));
        }
        servers.insert(id, commands);
    }
}

async fn serve(id: EnvironmentId, mut commands: UnboundedReceiver<ServerEffect>, deliver: Deliver) {
    let mut server: Option<MockServer> = None;
    // The only lasting hold on the list of the current run: dropping it closes the list.
    let mut problems = Arc::<Problems>::default();
    while let Some(command) = commands.recv().await {
        if let ServerEffect::Update {
            environment,
            disabled_routes,
        } = command
        {
            update(id, server.as_ref(), *environment, disabled_routes, &deliver);
            continue;
        }
        if matches!(command, ServerEffect::Start { .. }) {
            // The window has emptied its list for the new run, so nothing more of the old one is
            // told, also not what fails while its server stops.
            drop(mem::take(&mut problems));
        }
        if let Some(running) = server.take() {
            running.stop(STOP_LIMIT).await;
        }
        match command {
            ServerEffect::Start {
                environment,
                options,
                transactions,
            } => {
                let events = events(id, Arc::clone(&deliver), Arc::downgrade(&problems));
                // In a task of its own, so that a panic becomes an error on this Environment.
                let start = MockServer::start_with(*environment, *options, events, transactions);
                let started = spawn(start).await;
                let result = match started {
                    Ok(Ok(started)) => {
                        let port = started.address().port();
                        server = Some(started);
                        Ok(port)
                    }
                    Ok(Err(error)) => Err(error.to_string()),
                    Err(error) => Err(error.to_string()),
                };
                deliver(Action::Server(ServerAction::Started(id, result)));
            }
            ServerEffect::Stop => deliver(Action::Server(ServerAction::Stopped(id))),
            // Handled above, without stopping.
            ServerEffect::Update { .. } => {}
        }
    }
    if let Some(running) = server {
        running.stop(STOP_LIMIT).await;
    }
}

fn update(
    id: EnvironmentId,
    server: Option<&MockServer>,
    environment: Environment,
    disabled_routes: Vec<String>,
    deliver: &Deliver,
) {
    let updated = server.map(|server| server.update(environment, disabled_routes));
    if let Some(Err(error)) = updated {
        let problem = format!("The changes are not served: {error}");
        deliver(Action::ServerProblem(id, problem));
    }
}

/// The different errors of one run not told yet, up to as many as the window lists, as one can come
/// with every request.
type Problems = Mutex<Vec<String>>;

/// What arrived at one Mock Server since the window was last told. It is told at most once in a
/// while, however much arrives.
struct Arrivals {
    id: EnvironmentId,
    deliver: Deliver,
    waiting: Arc<AtomicBool>,
    /// The server keeps none of what WebSocket Routes tell of, so it is gathered here.
    sockets: Arc<Mutex<VecDeque<SocketEntry>>>,
    /// Gone once another run has taken this one's place.
    problems: Weak<Problems>,
    runtime: Handle,
}

impl Arrivals {
    fn new(id: EnvironmentId, deliver: Deliver, problems: Weak<Problems>) -> Self {
        Self {
            id,
            deliver,
            waiting: Arc::default(),
            sockets: Arc::default(),
            problems,
            runtime: Handle::current(),
        }
    }

    fn tell(&self) {
        if self.waiting.swap(true, Ordering::AcqRel) {
            return;
        }
        let (id, deliver) = (self.id, Arc::clone(&self.deliver));
        let (waiting, sockets) = (Arc::clone(&self.waiting), Arc::clone(&self.sockets));
        let problems = Weak::clone(&self.problems);
        self.runtime.spawn(async move {
            sleep(ARRIVALS).await;
            waiting.store(false, Ordering::Release);
            let problems = problems.upgrade().map_or_else(Vec::new, |list| {
                mem::take(&mut *list.lock().unwrap_or_else(PoisonError::into_inner))
            });
            for problem in problems {
                deliver(Action::ServerProblem(id, problem));
            }
            let mut gathered = sockets.lock().unwrap_or_else(PoisonError::into_inner);
            let sockets = gathered.drain(..).collect();
            drop(gathered);
            deliver(Action::Logs(LogsAction::Arrived(id, sockets)));
        });
    }

    fn socket(&self, connection: Arc<WebSocketConnection>, event: SocketEvent) {
        let entry = SocketEntry {
            time: SystemTime::now(),
            connection,
            event,
        };
        let mut gathered = self.sockets.lock().unwrap_or_else(PoisonError::into_inner);
        // No list keeps more than this.
        if gathered.len() >= MAX_TRANSACTIONS {
            gathered.pop_front();
        }
        gathered.push_back(entry);
        drop(gathered);
        self.tell();
    }

    fn problem(&self, problem: String) {
        if let Some(list) = self.problems.upgrade() {
            let mut gathered = list.lock().unwrap_or_else(PoisonError::into_inner);
            if !gathered.contains(&problem) {
                // The window lists the newest, and no more of them.
                if gathered.len() >= MAX_PROBLEMS {
                    gathered.remove(0);
                }
                gathered.push(problem);
            }
        }
        self.tell();
    }

    fn purged(&self) {
        let mut gathered = self.sockets.lock().unwrap_or_else(PoisonError::into_inner);
        gathered.clear();
        drop(gathered);
        (self.deliver)(Action::Logs(LogsAction::Purged(self.id)));
    }
}

/// What one Mock Server reports: what arrived, and its errors.
fn events(
    id: EnvironmentId,
    deliver: Deliver,
    problems: Weak<Problems>,
) -> impl Fn(Event) + Send + Sync + 'static {
    let arrivals = Arrivals::new(id, deliver, problems);
    move |event| {
        let (message, route) = match event {
            Event::Transaction(_) => return arrivals.tell(),
            Event::Cleared => return arrivals.purged(),
            Event::Error { message, route } => (message, route),
            Event::WebSocketOpened(connection) => {
                return arrivals.socket(connection, SocketEvent::Connected);
            }
            Event::WebSocketMessage {
                connection,
                message,
                truncated,
            } => {
                let event = SocketEvent::Message {
                    text: message,
                    truncated,
                };
                return arrivals.socket(connection, event);
            }
            Event::WebSocketClosed {
                connection,
                code,
                reason,
            } => return arrivals.socket(connection, SocketEvent::Closed { code, reason }),
        };
        arrivals.problem(match route {
            Some(route) => format!("{}: {message}", route.path),
            None => message,
        });
    }
}
