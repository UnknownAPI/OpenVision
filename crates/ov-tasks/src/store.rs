//! Records of tasks in a folder that several programs share: `k0001.json`
//! per task, `p1234.json` per program that lives, `k0001.stop` where one asks
//! another to stop. Every file is written whole; none is ever locked.

use std::path::{Path, PathBuf};
use std::time::Duration;

use ov_data::{Numbered, Result, now, pretty, read_json, replace};

use crate::record::{Program, TaskRecord, TaskStatus};
use crate::{id_of, number_of};

const NUMBERS: Numbered = Numbered {
    letter: 'k',
    extension: ".json",
};

/// A program writes its file four times a second; one that is this late has
/// ended, or the computer slept.
const SILENT: Duration = Duration::from_secs(10);

pub(crate) struct Store {
    folder: PathBuf,
}

impl Store {
    pub fn open(folder: &Path, kept: usize) -> Result<Self> {
        std::fs::create_dir_all(folder).map_err(|e| {
            let text = format!("cannot create `{}`: {e}", folder.display());
            ov_core::data::DataError::new("io", text)
        })?;
        let store = Self {
            folder: folder.to_path_buf(),
        };
        store.clean(kept);
        Ok(store)
    }

    /// Removes the oldest records beyond what is kept, and what programs
    /// left that have ended. What tasks made is not here and stays.
    fn clean(&self, kept: usize) {
        let ids = NUMBERS.ids(&self.folder);
        for id in ids.iter().take(ids.len().saturating_sub(kept)) {
            let over = number_of(id)
                .and_then(|n| self.read(n))
                .is_none_or(|r| r.status.is_over());
            if over {
                let _ = std::fs::remove_file(self.folder.join(format!("{id}.json")));
                let _ = std::fs::remove_file(self.folder.join(format!("{id}.stop")));
            }
        }
        for entry in std::fs::read_dir(&self.folder)
            .into_iter()
            .flatten()
            .flatten()
        {
            let name = entry.file_name().to_string_lossy().into_owned();
            let process = (name.strip_prefix('p')).and_then(|n| n.strip_suffix(".json"));
            if process.is_some_and(|p| p.parse::<u32>().is_ok()) && !fresh(&entry.path()) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }

    fn file(&self, number: u64) -> PathBuf {
        self.folder.join(format!("{}.json", id_of(number)))
    }

    /// The next number, also when another program takes one now.
    pub fn take(&self) -> Result<u64> {
        let (id, _) = NUMBERS.take(&self.folder)?;
        number_of(&id).map_or_else(|| crate::unknown(&id), Ok)
    }

    /// A record that cannot be written is not worth ending the task for.
    pub fn write(&self, record: &TaskRecord) {
        if let (Some(n), Ok(text)) = (number_of(&record.id), pretty(record)) {
            let _ = replace(&self.file(n), &text);
        }
    }

    pub fn read(&self, number: u64) -> Option<TaskRecord> {
        let mut record: TaskRecord = read_json(&self.file(number)).ok()?;
        if !record.status.is_over() && !self.lives(&record.program) {
            record.status = TaskStatus::Interrupted;
            record.waits_for = None;
            record.ended = Some(now());
            // Who finds it first writes it down.
            self.write(&record);
        }
        Some(record)
    }

    pub fn read_all(&self) -> Vec<TaskRecord> {
        (NUMBERS.ids(&self.folder).iter())
            .filter_map(|id| self.read(number_of(id)?))
            .collect()
    }

    fn life(&self, program: &Program) -> PathBuf {
        self.folder.join(format!("p{}.json", program.process))
    }

    /// This program lives.
    pub fn alive(&self, program: &Program) {
        if let Ok(text) = pretty(program) {
            let _ = std::fs::write(self.life(program), text);
        }
    }

    fn lives(&self, program: &Program) -> bool {
        program.process == std::process::id() || fresh(&self.life(program))
    }

    pub fn ask_to_stop(&self, number: u64) -> Result<()> {
        replace(&self.folder.join(format!("{}.stop", id_of(number))), b"")
    }

    pub fn asked_to_stop(&self) -> Vec<u64> {
        let stop = Numbered {
            extension: ".stop",
            ..NUMBERS
        };
        (stop.ids(&self.folder).iter())
            .filter_map(|id| number_of(id))
            .collect()
    }

    pub fn heard(&self, number: u64) {
        let _ = std::fs::remove_file(self.folder.join(format!("{}.stop", id_of(number))));
    }
}

/// Whether a file was written a moment ago.
fn fresh(file: &Path) -> bool {
    std::fs::metadata(file)
        .and_then(|m| m.modified())
        .is_ok_and(|t| t.elapsed().map_or(true, |e| e < SILENT))
}
