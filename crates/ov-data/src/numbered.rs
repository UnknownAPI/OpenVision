//! Things kept in a folder under a letter and a number: `t0001`, `t0002`.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use ov_core::data::DataError;

use crate::files::{Result, read, replace};

/// What is numbered: folders, or files when there is an extension. A number
/// is given once: what is deleted may still be named somewhere, and another
/// thing must not be taken for it.
#[derive(Clone, Copy, Debug)]
pub struct Numbered {
    pub letter: char,
    /// `.json` for files; nothing for folders.
    pub extension: &'static str,
}

impl Numbered {
    fn number(self, id: &str) -> Option<u64> {
        let digits = id.strip_prefix(self.letter)?;
        let fine = (1..20).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit());
        fine.then(|| digits.parse().ok()).flatten()
    }

    /// Whether it is one of these ids, and with that no path to elsewhere.
    pub fn is(self, id: &str) -> bool {
        self.number(id).is_some()
    }

    /// What there is, the oldest first.
    pub fn ids(self, folder: &Path) -> Vec<String> {
        let mut all: Vec<(u64, String)> = (std::fs::read_dir(folder).into_iter().flatten())
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().into_string().ok()?;
                let id = name.strip_suffix(self.extension)?;
                Some((self.number(id)?, id.to_owned()))
            })
            .collect();
        all.sort();
        all.into_iter().map(|(_, id)| id).collect()
    }

    /// Takes the next number, also when another program does the same, and
    /// makes the empty folder or file for it.
    pub fn take(self, folder: &Path) -> Result<(String, PathBuf)> {
        let io = |e: std::io::Error| {
            DataError::new(
                "io",
                format!("cannot create in `{}`: {e}", folder.display()),
            )
        };
        std::fs::create_dir_all(folder).map_err(io)?;
        let highest = folder.join(format!("last-{}", self.letter));
        let given = (read(&highest).ok())
            .and_then(|b| self.number(std::str::from_utf8(&b).ok()?.trim()))
            .unwrap_or(0);
        let there = self.ids(folder).last().and_then(|id| self.number(id));
        let mut number = given.max(there.unwrap_or(0));
        loop {
            number += 1;
            let id = format!("{}{number:04}", self.letter);
            let place = folder.join(format!("{id}{}", self.extension));
            let made = if self.extension.is_empty() {
                std::fs::create_dir(&place)
            } else {
                (std::fs::OpenOptions::new().write(true).create_new(true))
                    .open(&place)
                    .map(drop)
            };
            match made {
                Ok(()) => {
                    replace(&highest, id.as_bytes())?;
                    return Ok((id, place));
                }
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
                Err(e) => return Err(io(e)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_is_given_once() {
        let folder = std::env::temp_dir().join(format!("ov-numbered-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        for (letter, extension) in [('t', ""), ('s', ".json")] {
            let n = Numbered { letter, extension };
            let (first, _) = n.take(&folder).unwrap();
            let (second, place) = n.take(&folder).unwrap();
            assert_eq!(n.ids(&folder), [first.clone(), second.clone()]);
            assert_eq!(second, format!("{letter}0002"));
            if extension.is_empty() {
                std::fs::remove_dir(&place).unwrap();
            } else {
                std::fs::remove_file(&place).unwrap();
            }
            assert_eq!(n.take(&folder).unwrap().0, format!("{letter}0003"));
            // A folder of an older version, or one that lost its note.
            std::fs::remove_file(folder.join(format!("last-{letter}"))).unwrap();
            assert_eq!(n.take(&folder).unwrap().0, format!("{letter}0004"));
            assert!(n.is(&first) && !n.is("../x") && !n.is("") && !n.is(&letter.to_string()));
        }
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
