//! Small things the app needs from the core: a note's checklist count
//! (TODO-DESIGN §4: the "2/5" on a row) and putting a conflict copy aside
//! when the user closes its notice (§13.3).

use std::fs;
use std::path::Path;

use crate::store::{Store, WriteError, free_name};

/// A note's checklist: (ticked, all) over its `- [ ]` / `- [x]` lines
/// (also `*` and `+` bullets, and indented ones).
pub fn steps(note: &str) -> (usize, usize) {
    let mut c = (0, 0);
    for l in note.lines() {
        let l = l.trim_start();
        let Some(rest) = l.strip_prefix("- ").or_else(|| l.strip_prefix("* ")).or_else(|| l.strip_prefix("+ ")) else { continue };
        if rest.starts_with("[ ]") {
            c.1 += 1;
        } else if rest.starts_with("[x]") || rest.starts_with("[X]") {
            c.0 += 1;
            c.1 += 1;
        }
    }
    c
}

impl Store {
    /// Moves a conflict copy to `trash/conflicts/` (never deletes it) and
    /// forgets it; the user closed its notice.
    pub fn put_aside(&mut self, file: &Path) -> Result<(), WriteError> {
        if !self.conflicts.iter().any(|c| c.file == file) {
            return Err(WriteError::NotFound(file.display().to_string()));
        }
        {
            let _l = self.lock()?;
            let dir = self.roots().trash().join("conflicts");
            fs::create_dir_all(&dir)?;
            if file.exists() {
                fs::rename(file, free_name(&dir, file))?;
            }
        }
        self.reload();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Roots;

    #[test]
    fn steps_count_ticked_and_all() {
        assert_eq!(steps(""), (0, 0));
        assert_eq!(steps("- [x] 표\n- [ ] 그림\n  * [X] 안쪽\n- 그냥 줄\n[ ] 글머리 없음"), (2, 3));
    }

    #[test]
    fn a_conflict_copy_goes_aside_and_is_forgotten() {
        let p = std::env::temp_dir().join(format!("glasslet-todo-extra-{}", glasslet_shell::id::new()));
        let r = Roots::under(&p);
        let mut s = Store::load(r.clone());
        s.create(None, crate::NewTask { title: "a".into(), ..Default::default() }, 1_000).unwrap();
        let copy = r.lists().join("tasks.sync-conflict-20261203-101010-ABCDEFG.json");
        fs::write(&copy, fs::read_to_string(r.list_file("tasks")).unwrap()).unwrap();
        let mut s = Store::load(r.clone());
        assert_eq!(s.conflicts.len(), 1);
        s.put_aside(&copy).unwrap();
        assert!(s.conflicts.is_empty() && !copy.exists());
        assert_eq!(fs::read_dir(r.trash().join("conflicts")).unwrap().count(), 1);
        assert!(s.put_aside(&copy).is_err());
        let _ = fs::remove_dir_all(&p);
    }
}
