//! Durable custom-action requests and results, one file per request. After a
//! crash or a restart they tell Operations what never finished and what did.
//! Nothing here runs a command.
use crate::{
    actions::{ActionOutcome, CustomAction},
    state_io,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

const VERSION: u32 = 1;
/// Room for the longest selection a command line can take, and its output.
const RECORD_LIMIT: usize = 32 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Record {
    version: u32,
    pub action: CustomAction,
    #[serde(with = "crate::path_serde::sequence")]
    pub paths: Vec<PathBuf>,
    #[serde(with = "crate::path_serde")]
    pub directory: PathBuf,
    pub state: State,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub(crate) enum State {
    /// Queued or running when it was saved.
    Unfinished,
    CancelledBeforeStart,
    Ended(Outcome),
    CouldNotRun(String),
}

/// An outcome with its output as text, as Operations shows it.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Outcome {
    success: bool,
    exit_code: Option<i32>,
    cancelled: bool,
    stdout: String,
    stderr: String,
    stdout_truncated: bool,
    stderr_truncated: bool,
}

impl State {
    pub fn finished(result: Option<&Result<ActionOutcome, String>>) -> Self {
        match result {
            None => Self::CancelledBeforeStart,
            Some(Err(error)) => Self::CouldNotRun(error.clone()),
            Some(Ok(outcome)) => Self::Ended(Outcome {
                success: outcome.success,
                exit_code: outcome.exit_code,
                cancelled: outcome.cancelled,
                stdout: String::from_utf8_lossy(&outcome.stdout).into_owned(),
                stderr: String::from_utf8_lossy(&outcome.stderr).into_owned(),
                stdout_truncated: outcome.stdout_truncated,
                stderr_truncated: outcome.stderr_truncated,
            }),
        }
    }
}

impl From<Outcome> for ActionOutcome {
    fn from(outcome: Outcome) -> Self {
        Self {
            success: outcome.success,
            exit_code: outcome.exit_code,
            cancelled: outcome.cancelled,
            stdout: outcome.stdout.into_bytes(),
            stderr: outcome.stderr.into_bytes(),
            stdout_truncated: outcome.stdout_truncated,
            stderr_truncated: outcome.stderr_truncated,
        }
    }
}

/// The folder of records. Its owner holds the state directory exclusively.
pub(crate) struct ActionLog(PathBuf);

impl ActionLog {
    pub fn new(directory: PathBuf) -> Self {
        Self(directory)
    }

    fn path(&self, id: u64) -> PathBuf {
        self.0.join(format!("{id}.json"))
    }

    /// Every readable record, and the highest number in use. A record from a
    /// newer version is left alone, and its number is never taken again.
    pub fn load(&self) -> (BTreeMap<u64, Record>, u64) {
        let mut records = BTreeMap::new();
        let mut highest = 0;
        let entries = match fs::read_dir(&self.0) {
            Ok(entries) => entries,
            Err(error) => {
                if error.kind() != io::ErrorKind::NotFound {
                    eprintln!("canopa-files: saved custom actions: {error}");
                }
                return (records, highest);
            }
        };
        for path in entries.flatten().map(|entry| entry.path()) {
            let Some(id) = number(&path) else {
                continue;
            };
            highest = highest.max(id);
            match state_io::read_json::<Record>(&path, RECORD_LIMIT) {
                Ok(record) if record.version == VERSION => {
                    records.insert(id, record);
                }
                Ok(_) => {}
                Err(error) => eprintln!("canopa-files: {}: {error}", path.display()),
            }
        }
        (records, highest)
    }

    pub fn save(
        &self,
        id: u64,
        action: &CustomAction,
        paths: &[PathBuf],
        directory: &Path,
        state: State,
    ) -> io::Result<()> {
        let record = Record {
            version: VERSION,
            action: action.clone(),
            paths: paths.to_vec(),
            directory: directory.to_owned(),
            state,
        };
        state_io::write_json(&self.path(id), &record, RECORD_LIMIT)
    }

    pub fn remove(&self, id: u64) -> io::Result<()> {
        match fs::remove_file(self.path(id)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }
}

fn number(path: &Path) -> Option<u64> {
    (path.extension()? == "json")
        .then(|| path.file_stem()?.to_str()?.parse().ok())
        .flatten()
}
