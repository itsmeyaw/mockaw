//! Ways to get an Environment into the app, and out of it: copies of Mockoon's, the example,
//! duplicates and `OpenAPI` specifications.

use std::collections::HashSet;
use std::path::PathBuf;

use mockaw_core::openapi::Format;
use mockaw_core::{Environment, Method, Opened, Route};
use mockaw_server::OpenedFile;

use super::change::Changed;
use super::{
    BackgroundEffect, Content, Document, Effect, EnvironmentId, FileEffect, HarExport, ImportStep,
    View, WindowEffect, Workspace, method_label,
};

/// An Environment of Mockoon's that can be copied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    /// Mockoon's file, which is only read.
    pub source: PathBuf,
    /// The name of the copy.
    pub file_name: String,
    pub name: String,
    pub uuid: String,
    /// Why it cannot be copied.
    pub problem: Option<String>,
    /// UUIDs of the Routes Mockoon had switched off.
    pub disabled_routes: Vec<String>,
    /// UUIDs of the Folders Mockoon had closed.
    pub collapsed_folders: Vec<String>,
    pub chosen: bool,
}

/// The question whether to copy Mockoon's Environments.
#[derive(Debug, Default)]
pub struct Offer {
    pub searching: bool,
    pub candidates: Vec<Candidate>,
}

/// Work on files for the library, and the link for the `mockaw` command.
#[derive(Debug)]
pub enum Job {
    /// `None` looks in the usual places.
    FindMockoon {
        folder: Option<PathBuf>,
        asked: bool,
        /// Counts the searches, so that only the newest one's result is taken.
        search: u64,
    },
    CopyMockoon {
        candidates: Vec<Candidate>,
        into: PathBuf,
    },
    Example {
        into: PathBuf,
    },
    Import {
        /// A path or a URL.
        specification: String,
        into: PathBuf,
    },
    Reimport {
        /// A path or a URL.
        specification: String,
        number: u64,
    },
    Export {
        environment: Box<Environment>,
        to: PathBuf,
        format: Format,
    },
    ExportHar {
        export: Box<HarExport>,
        to: PathBuf,
    },
    /// Links the command inside the app to where terminals look.
    InstallCli(PathBuf),
}

impl Job {
    /// Whether it can take long, so that saves must not wait for it. The password for
    /// [`Job::InstallCli`] is waited for as long as the user takes.
    pub(crate) const fn waits(&self) -> bool {
        matches!(
            self,
            Self::Import { .. } | Self::Reimport { .. } | Self::InstallCli(_)
        )
    }
}

/// What came of a [`Job`].
#[derive(Debug)]
pub enum Report {
    Mockoon {
        candidates: Vec<Candidate>,
        asked: bool,
        search: u64,
    },
    /// An import is over. `into` is now to be opened, with what was left out, or there is a
    /// problem.
    Imported {
        into: PathBuf,
        result: Result<Vec<String>, String>,
    },
    /// Files that are now to be opened.
    Added {
        paths: Vec<PathBuf>,
        /// The copied Environments of Mockoon, for what their files do not hold.
        copied: Vec<Candidate>,
        problems: Vec<String>,
    },
    /// What was written, in words, or why it was not.
    Exported(Result<String, String>),
    /// What a HAR file that was written holds.
    ExportedHar(String),
    /// What to tell of the `mockaw` command, `None` if the user cancelled, or why it was not
    /// installed.
    CliInstalled(Result<Option<String>, String>),
    /// A specification that was imported, to be added to an open Environment.
    Reimport {
        number: u64,
        found: Result<Box<OpenedFile>, String>,
    },
}

#[derive(Debug)]
pub enum LibraryAction {
    /// Looks for Mockoon's Environments, in the given folder of Mockoon's or the usual places.
    FindMockoon(Option<PathBuf>),
    Choose(usize),
    CopyChosen,
    DismissOffer,
    Example,
    Duplicate(EnvironmentId, PathBuf),
    Import {
        /// A path or a URL.
        specification: String,
        into: PathBuf,
    },
    /// Reads a specification, a path or a URL, to add what is new in it to an open Environment.
    Reimport(EnvironmentId, String),
    /// Adds what the preview lists.
    ApplyReimport,
    DismissReimport,
    Export(EnvironmentId, PathBuf, Format),
    /// The file of this entry is an `OpenAPI` specification, which is imported and not opened.
    Specification(EnvironmentId),
    /// Asking where to save what specifications describe.
    Queue(ImportStep),
    /// Says something for a moment about files that wait.
    Tell(String),
    /// Has terminals find the command inside the app, as macOS needs.
    InstallCli,
    Done(Report),
}

/// A reimport on its way, or waiting for the user to look at it.
#[derive(Debug)]
pub struct Reimporting {
    pub id: EnvironmentId,
    /// `None` while the specification is being read.
    pub found: Option<Found>,
    /// Counts the reimports, so that only the newest one's result is taken.
    number: u64,
}

/// What a specification has that an Environment does not.
/// A Route, or a Response of one, that an Environment does not have yet.
#[derive(Debug)]
pub struct Addition {
    pub method: Method,
    /// The method and the path of the Route.
    pub route: (String, String),
    /// The status code of a new Response of a Route that is there already.
    pub response: Option<u16>,
}

#[derive(Debug)]
pub struct Found {
    pub new: Vec<Addition>,
    /// All the specification describes.
    imported: Box<OpenedFile>,
}

impl Addition {
    fn new(route: &Route, response: Option<u16>) -> Self {
        Self {
            method: route.method,
            route: (method_label(route), format!("/{}", route.endpoint)),
            response,
        }
    }
}

fn plural(count: usize) -> &'static str {
    if count == 1 { "" } else { "s" }
}

/// Good news, which mostly goes away by itself.
#[derive(Debug)]
pub struct Note {
    pub words: String,
    /// Counts the notes, to tell one from the next.
    pub number: u64,
}

impl Workspace {
    /// Says what went well, on screen and to screen readers.
    pub(super) fn tell(&mut self, words: String) -> Vec<Effect> {
        let mut effects = self.tell_until_closed(words);
        let hide = Box::new(super::Action::Dismiss(super::Dismiss::NoteOver(self.notes)));
        effects.push(BackgroundEffect::Later(super::NOTE_TIME, hide).into());
        effects
    }

    /// Like [`Self::tell`], for what takes longer to read or has to be acted on.
    fn tell_until_closed(&mut self, words: String) -> Vec<Effect> {
        self.notes += 1;
        let number = self.notes;
        self.note = Some(super::Note {
            words: words.clone(),
            number,
        });
        vec![WindowEffect::Announce(words).into()]
    }

    pub(super) fn library(&mut self, action: LibraryAction) -> Vec<Effect> {
        match action {
            LibraryAction::FindMockoon(folder) => {
                self.offer = Some(Offer {
                    searching: true,
                    candidates: Vec::new(),
                });
                vec![self.find_mockoon(folder, true)]
            }
            LibraryAction::Choose(index) => {
                let offer = self.offer.as_mut();
                let candidate = offer.and_then(|o| o.candidates.get_mut(index));
                if let Some(candidate) = candidate.filter(|c| c.problem.is_none()) {
                    candidate.chosen = !candidate.chosen;
                }
                Vec::new()
            }
            LibraryAction::CopyChosen => self.copy_chosen(),
            LibraryAction::DismissOffer => {
                self.offer = None;
                Vec::new()
            }
            LibraryAction::Example => self.job_in_storage(|into| Job::Example { into }),
            LibraryAction::Duplicate(id, path) => self.duplicate(id, path).unwrap_or_default(),
            LibraryAction::Import {
                specification,
                into,
            } => self.import(specification, into),
            LibraryAction::Reimport(id, specification) => self.reimport(id, specification),
            LibraryAction::ApplyReimport => self.apply_reimport(),
            LibraryAction::DismissReimport => {
                self.reimport = None;
                Vec::new()
            }
            LibraryAction::Export(id, to, format) => self.export(id, to, format),
            LibraryAction::Specification(id) => self.specification(id),
            LibraryAction::Queue(step) => self.queue(step),
            LibraryAction::Tell(words) => self.tell(words),
            LibraryAction::InstallCli => {
                let command = self.app_command.clone();
                let job = command.map(|c| Effect::from(FileEffect::Job(Job::InstallCli(c))));
                job.into_iter().collect()
            }
            LibraryAction::Done(report) => self.done(report),
        }
    }

    fn reimport(&mut self, id: EnvironmentId, specification: String) -> Vec<Effect> {
        self.reimports += 1;
        let number = self.reimports;
        self.reimport = Some(Reimporting {
            id,
            found: None,
            number,
        });
        vec![
            FileEffect::Job(Job::Reimport {
                specification,
                number,
            })
            .into(),
        ]
    }

    /// Shows what the specification would add.
    fn preview(&mut self, number: u64, found: Result<Box<OpenedFile>, String>) -> Vec<Effect> {
        let waiting = self.reimport.as_ref().filter(|r| r.number == number);
        // Cancelled, or another one was asked for since.
        let Some(id) = waiting.map(|r| r.id) else {
            return Vec::new();
        };
        let imported = match found {
            Ok(imported) => imported,
            Err(problem) => {
                self.reimport = None;
                self.messages.push(problem);
                return Vec::new();
            }
        };
        let document = self.environment(id).and_then(|e| e.document());
        let Some(document) = document else {
            self.reimport = None;
            return Vec::new();
        };
        let environment = &document.environment;
        let plan = environment.plan_reimport(imported.environment.clone());
        if plan.is_empty() {
            self.reimport = None;
            self.set_left_out(id, imported.left_out);
            return self.tell("The specification has nothing new".to_owned());
        }
        let routes = plan.routes.iter();
        let routes = routes.map(|route| Addition::new(route, None));
        let responses = plan.responses.iter().filter_map(|(uuid, response)| {
            let route = environment.routes.iter().find(|r| &r.uuid == uuid)?;
            Some(Addition::new(route, Some(response.status_code)))
        });
        let new = routes.chain(responses).collect();
        if let Some(reimport) = &mut self.reimport {
            reimport.found = Some(Found { new, imported });
        }
        Vec::new()
    }

    fn apply_reimport(&mut self) -> Vec<Effect> {
        let Some(Reimporting {
            id,
            found: Some(found),
            ..
        }) = self.reimport.take()
        else {
            return Vec::new();
        };
        let OpenedFile {
            environment,
            left_out,
            ..
        } = *found.imported;
        let mut added = None;
        let mut effects = self.change(id, |workspace| {
            let document = workspace.environment_mut(id)?.document_mut()?;
            // Planned again: a reload may have changed the Environment since the preview.
            let plan = document.environment.plan_reimport(environment);
            let new = !plan.is_empty();
            added = Some((plan.routes.len(), plan.responses.len()));
            document.environment.apply_reimport(plan);
            // Said also if nothing is new any more, which saves nothing.
            workspace.set_left_out(id, left_out);
            workspace.select(Some(id));
            workspace.view = View::Routes;
            new.then_some(Changed::ContentAtOnce)
        });
        if let Some((routes, responses)) = added {
            effects.extend(self.tell(format!(
                "Added {routes} Route{} and {responses} Response{}",
                plural(routes),
                plural(responses),
            )));
        }
        effects
    }

    /// Tells what an import for this Environment left out, in the place of an import before.
    pub(super) fn set_left_out(&mut self, id: EnvironmentId, left_out: Vec<String>) {
        if let Some(entry) = self.environment_mut(id) {
            entry.left_out = left_out;
        }
    }

    /// Starts a search for Mockoon's Environments, which replaces any that still runs.
    pub(super) fn find_mockoon(&mut self, folder: Option<PathBuf>, asked: bool) -> Effect {
        self.searches += 1;
        FileEffect::Job(Job::FindMockoon {
            folder,
            asked,
            search: self.searches,
        })
        .into()
    }

    fn job_in_storage(&mut self, job: impl FnOnce(PathBuf) -> Job) -> Vec<Effect> {
        if let Some(folder) = self.storage_folder() {
            vec![FileEffect::Job(job(folder)).into()]
        } else {
            let message = "There is no folder to put new Environments in. Set one in Settings.";
            self.messages.push(message.to_owned());
            Vec::new()
        }
    }

    fn copy_chosen(&mut self) -> Vec<Effect> {
        let Some(offer) = self.offer.take() else {
            return Vec::new();
        };
        let candidates: Vec<Candidate> =
            offer.candidates.into_iter().filter(|c| c.chosen).collect();
        if candidates.is_empty() {
            return Vec::new();
        }
        self.job_in_storage(|into| Job::CopyMockoon { candidates, into })
    }

    /// Whether `path` is open already, which the user is then told.
    pub(super) fn refuse_open(&mut self, path: &std::path::Path) -> bool {
        let open = self.environments.iter().any(|e| e.path == path);
        if open {
            let message = format!("{} is already open.", path.display());
            self.messages.push(message);
        }
        open
    }

    /// A copy of an Environment in a new file, with new UUIDs and its own port. `None` if it
    /// cannot be made.
    pub(super) fn duplicate(&mut self, id: EnvironmentId, path: PathBuf) -> Option<Vec<Effect>> {
        if self.refuse_open(&path) {
            return None;
        }
        let position = self.environments.iter().position(|e| e.id == id)?;
        let original = &self.environments[position].document()?.environment;
        // Everything the original holds counts as taken, so the copy renews all of it.
        let mut taken = HashSet::new();
        original.clone().renew_duplicate_uuids(&mut taken);
        let mut copy = original.clone();
        copy.renew_duplicate_uuids(&mut taken);
        copy.name.push_str(" (copy)");
        copy.port = self.free_port();
        Some(self.add_new(position + 1, path, copy))
    }

    /// Lists, selects and writes an Environment that has no file yet.
    pub(super) fn add_new(
        &mut self,
        position: usize,
        path: PathBuf,
        environment: Environment,
    ) -> Vec<Effect> {
        let (id, _) = self.add(position, path);
        self.select(Some(id));
        self.view = View::Routes;
        let Some(entry) = self.environment_mut(id) else {
            return Vec::new();
        };
        let opened = Opened {
            environment,
            repairs: Vec::new(),
            explained: Vec::new(),
            disabled_routes: Vec::new(),
            collapsed_folders: Vec::new(),
        };
        entry.content = Content::Loaded(Box::new(Document::new(opened)));
        let mut effects = self.remember();
        effects.extend(self.write_new(id));
        effects
    }

    fn export(&mut self, id: EnvironmentId, to: PathBuf, format: Format) -> Vec<Effect> {
        if self.refuse_open(&to) {
            return Vec::new();
        }
        let document = self.environment(id).and_then(|e| e.document());
        let Some(document) = document else {
            return Vec::new();
        };
        let environment = Box::new(document.environment.clone());
        vec![
            FileEffect::Job(Job::Export {
                environment,
                to,
                format,
            })
            .into(),
        ]
    }

    fn done(&mut self, report: Report) -> Vec<Effect> {
        match report {
            Report::Mockoon {
                candidates,
                asked,
                search,
            } => {
                if search == self.searches {
                    self.offered(candidates, asked);
                }
                Vec::new()
            }
            Report::Imported { into, result } => self.imported(into, result),
            Report::Added {
                paths,
                copied,
                problems,
            } => {
                self.messages.extend(problems);
                let count = paths.len();
                // `copied` names the files of `paths`, in the same order.
                for (path, candidate) in paths.iter().zip(&copied) {
                    let disabled = candidate.disabled_routes.clone();
                    let collapsed = candidate.collapsed_folders.clone();
                    self.remembered
                        .disabled_routes
                        .insert(path.clone(), disabled);
                    self.remembered
                        .collapsed_folders
                        .insert(path.clone(), collapsed);
                }
                let mut effects = self.open(paths);
                if !copied.is_empty() && count > 0 {
                    let plural = if count == 1 { "" } else { "s" };
                    effects.extend(self.tell(format!("Copied {count} Environment{plural}")));
                }
                effects
            }
            Report::Reimport { number, found } => self.preview(number, found),
            Report::Exported(Ok(words)) | Report::CliInstalled(Ok(Some(words))) => self.tell(words),
            Report::CliInstalled(Ok(None)) => Vec::new(),
            Report::ExportedHar(words) => self.tell_until_closed(words),
            Report::Exported(Err(problem)) | Report::CliInstalled(Err(problem)) => {
                self.messages.push(problem);
                Vec::new()
            }
        }
    }

    /// Shows what was found. At the first start, only if there is something to copy.
    fn offered(&mut self, mut candidates: Vec<Candidate>, asked: bool) {
        let open: HashSet<&str> = self
            .environments
            .iter()
            .filter_map(|e| Some(e.document()?.environment.uuid.as_str()))
            .collect();
        for candidate in &mut candidates {
            candidate.chosen =
                candidate.problem.is_none() && !open.contains(candidate.uuid.as_str());
        }
        let wanted = if asked {
            // Closed while the search ran.
            self.offer.is_some()
        } else {
            !candidates.is_empty()
        };
        self.offer = wanted.then_some(Offer {
            searching: false,
            candidates,
        });
    }
}
