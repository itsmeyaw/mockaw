//! The file work of the library: copies of Mockoon's Environments, the example and `OpenAPI`
//! specifications. Everything here blocks.

use std::fs::{self, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use mockaw_core::openapi::{self, ImportError};
use mockaw_core::{Environment, replace_file, replace_file_with};
use mockaw_server::{OpenedFile, References, open};
use tokio::runtime::Handle;

use crate::state::{Candidate, HarExport, Job, Report};
use crate::{mockoon, terminal};

/// A small Environment that shows what a mock can do.
const EXAMPLE: &str = include_str!("example.json");

/// Writes a file in `folder` under `name`, or with a number added if that is taken. Nothing is
/// written over.
fn create(folder: &Path, name: &str, content: &[u8]) -> io::Result<PathBuf> {
    fs::create_dir_all(folder)?;
    let stem = name.strip_suffix(".json").unwrap_or(name);
    let mut number = 1;
    loop {
        let file = if number == 1 {
            format!("{stem}.json")
        } else {
            format!("{stem}-{number}.json")
        };
        let path = folder.join(file);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                file.write_all(content)?;
                file.sync_all()?;
                return Ok(path);
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => number += 1,
            Err(error) => return Err(error),
        }
    }
}

fn added(paths: Vec<PathBuf>, copied: Vec<Candidate>, problems: Vec<String>) -> Report {
    Report::Added {
        paths,
        copied,
        problems,
    }
}

fn copy(candidates: Vec<Candidate>, into: &Path) -> Report {
    let (mut paths, mut copied, mut problems) = (Vec::new(), Vec::new(), Vec::new());
    for candidate in candidates {
        let written = mockoon::content(&candidate.source).and_then(|content| {
            create(into, &candidate.file_name, &content).map_err(|error| error.to_string())
        });
        match written {
            Ok(path) => {
                paths.push(path);
                copied.push(candidate);
            }
            Err(error) => problems.push(format!("Cannot copy {}: {error}", candidate.name)),
        }
    }
    added(paths, copied, problems)
}

fn example(into: &Path) -> Report {
    let written = complete(EXAMPLE).and_then(|content| {
        create(into, "example.json", &content).map_err(|error| error.to_string())
    });
    match written {
        Ok(path) => added(vec![path], Vec::new(), Vec::new()),
        Err(error) => {
            let problem = format!("Cannot write the example: {error}");
            added(Vec::new(), Vec::new(), vec![problem])
        }
    }
}

/// The example names only what matters to it. The rest gets its default, so that opening the file
/// reports no repairs.
fn complete(example: &str) -> Result<Vec<u8>, String> {
    let opened = Environment::parse_or_repair(example).map_err(|error| error.to_string())?;
    let json = opened.environment.to_json();
    json.map(String::into_bytes)
        .map_err(|error| error.to_string())
}

/// Imports the specification at a path or a URL. Waits, so it is called on a thread of the runtime
/// that may.
fn read_specification(from: &str) -> Result<OpenedFile, String> {
    let opened = Handle::current().block_on(open(from, None, References::Followed));
    let opened = opened.map_err(|failure| failure.to_string())?;
    if opened.specification {
        Ok(opened)
    } else {
        Err(ImportError::NotASpecification.to_string())
    }
}

/// Gives what was left out.
fn import(specification: &str, into: &Path) -> Result<Vec<String>, String> {
    let itself = fs::canonicalize(specification)
        .is_ok_and(|from| fs::canonicalize(into).is_ok_and(|into| into == from));
    if itself {
        return Err(
            "the new Environment File would replace the specification, so choose another name"
                .to_owned(),
        );
    }
    let opened = read_specification(specification)?;
    let json = opened.environment.to_json();
    let json = json.map_err(|error| error.to_string())?;
    replace_file(into, json.as_bytes()).map_err(|error| error.to_string())?;
    Ok(opened.left_out)
}

/// `count` of a thing, in words.
fn counted(count: usize, one: &str, many: &str) -> String {
    let noun = if count == 1 { one } else { many };
    format!("{count} {noun}")
}

/// Writes a HAR file and says what is in it and what is not.
fn export_har(export: &HarExport, to: &Path) -> Result<String, String> {
    let failed =
        |error: &dyn std::fmt::Display| format!("Cannot export to {}: {error}", to.display());
    let HarExport {
        transactions,
        origin,
        sensitive,
        sockets,
        ..
    } = export;
    let (mut entries, mut cut) = (0, 0);
    replace_file_with(to, *sensitive, |out| {
        let har = mockaw_server::har(transactions, origin, *sensitive, *sockets, out)?;
        // Nothing to keep: the file that is there stays.
        if har.entries == 0 {
            let none = "there is no request that a HAR file can hold";
            return Err(io::Error::other(none));
        }
        (entries, cut) = (har.entries, har.cut);
        Ok(())
    })
    .map_err(|error| failed(&error))?;
    let with = if *sensitive {
        " with sensitive data"
    } else {
        ""
    };
    let requests = counted(entries, "request", "requests");
    let mut words = format!("Exported {requests}{with}.");
    if *sockets > 0 {
        let left = counted(*sockets, "WebSocket connection", "WebSocket connections");
        words = format!("{words} Left out: {left}.");
    }
    let unusable = transactions.len() - entries;
    if unusable > 0 {
        let left = counted(unusable, "request", "requests");
        words = format!("{words} Left out: {left} without a usable URL.");
    }
    if cut > 0 {
        let cut = counted(cut, "body is", "bodies are");
        words = format!("{words} {cut} cut to 64 KiB and marked so.");
    }
    if !sensitive {
        words.push_str(
            " Known secrets are hidden. Tokens in your own headers or in paths are not: check \
             the file before you share it.",
        );
    }
    Ok(words)
}

/// `mockoon` are the folders searched when the job names none.
pub(crate) fn run(job: Job, mockoon: &[PathBuf]) -> Report {
    match job {
        Job::FindMockoon {
            folder,
            asked,
            search,
        } => {
            let candidates = match folder {
                Some(folder) => mockoon::find(&[folder]),
                None => mockoon::find(mockoon),
            };
            Report::Mockoon {
                candidates,
                asked,
                search,
            }
        }
        Job::CopyMockoon { candidates, into } => copy(candidates, &into),
        Job::Example { into } => example(&into),
        Job::InstallCli(command) => Report::CliInstalled(terminal::install_here(&command)),
        Job::Import {
            specification,
            into,
        } => {
            let result = import(&specification, &into)
                .map_err(|error| format!("Cannot import {specification}: {error}"));
            Report::Imported { into, result }
        }
        Job::Reimport {
            specification,
            number,
        } => {
            let found = read_specification(&specification)
                .map(Box::new)
                .map_err(|error| format!("Cannot reimport {specification}: {error}"));
            Report::Reimport { number, found }
        }
        Job::Export {
            environment,
            to,
            format,
        } => {
            let written = openapi::export(&environment, format)
                .map_err(|error| error.to_string())
                .and_then(|text| {
                    replace_file(&to, text.as_bytes()).map_err(|error| error.to_string())
                });
            let exported = written
                .map(|()| format!("Exported to {}", to.display()))
                .map_err(|error| format!("Cannot export to {}: {error}", to.display()));
            Report::Exported(exported)
        }
        Job::ExportHar { export, to } => match export_har(&export, &to) {
            Ok(words) => Report::ExportedHar(words),
            Err(problem) => Report::Exported(Err(problem)),
        },
    }
}
