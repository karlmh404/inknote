use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const SCAN_LIMIT: usize = 20_000;
const RESULT_LIMIT: usize = 200;

pub(super) struct SearchIndex {
    notes: Vec<(PathBuf, String)>,
    pub(super) truncated: bool,
}

impl SearchIndex {
    pub(super) fn scan(root: &Path) -> io::Result<Self> {
        Self::scan_with_limit(root, SCAN_LIMIT)
    }

    fn scan_with_limit(root: &Path, limit: usize) -> io::Result<Self> {
        let mut notes = Vec::new();
        let mut folders = vec![root.to_path_buf()];
        let mut visited = 0;
        let mut truncated = false;

        'scan: while let Some(folder) = folders.pop() {
            for entry in fs::read_dir(folder)? {
                if visited == limit {
                    truncated = true;
                    break 'scan;
                }

                visited += 1;

                let entry = entry?;
                let kind = entry.file_type()?;
                let path = entry.path();

                if entry.file_name().to_string_lossy().starts_with('.') {
                    continue;
                }

                if kind.is_dir() {
                    folders.push(path);
                } else if kind.is_file()
                    && path
                        .extension()
                        .and_then(|ext| ext.to_str())
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
                {
                    let relative = path.strip_prefix(root).unwrap_or(&path);

                    let key = relative.to_string_lossy().to_lowercase();

                    notes.push((path, key));
                }
            }
        }

        notes.sort_by(|a, b| a.0.cmp(&b.0));

        Ok(Self { notes, truncated })
    }

    pub(super) fn matching(&self, query: &str) -> (Vec<PathBuf>, usize) {
        let query = query.to_lowercase();

        let terms: Vec<&str> = query.split_whitespace().collect();

        let mut results = Vec::new();
        let mut total = 0;

        for (path, key) in &self.notes {
            if terms.iter().all(|term| key.contains(term)) {
                total += 1;

                if results.len() < RESULT_LIMIT {
                    results.push(path.clone());
                }
            }
        }

        (results, total)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temporary_folder() -> PathBuf {
        gtk::glib::mkdtemp(std::env::temp_dir().join("inknote-XXXXXX")).unwrap()
    }

    #[test]
    fn search_finds_nested_notes() {
        let root = temporary_folder();
        let physics = root.join("Physics");

        fs::create_dir(&physics).unwrap();
        fs::write(physics.join("Mechanics.md"), "").unwrap();

        let index = SearchIndex::scan(&root).unwrap();

        let (results, total) = index.matching("PHYSICS mechanics");

        assert_eq!(total, 1);
        assert_eq!(results, vec![physics.join("Mechanics.md")],);

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn search_ignores_hidden_and_non_markdown_files() {
        let root = temporary_folder();

        fs::write(root.join("Note.md"), "").unwrap();
        fs::write(root.join("Note.md.ink.json"), "").unwrap();
        fs::write(root.join("Note.txt"), "").unwrap();
        fs::write(root.join(".HiddenNote.md"), "").unwrap();

        let index = SearchIndex::scan(&root).unwrap();

        let (results, total) = index.matching("note");

        assert_eq!(total, 1);
        assert_eq!(results, vec![root.join("Note.md")]);

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn search_does_not_follow_symbolic_links() {
        let root = temporary_folder();
        let external = temporary_folder();

        fs::write(external.join("External.md"), "").unwrap();

        std::os::unix::fs::symlink(&external, root.join("External")).unwrap();

        let index = SearchIndex::scan(&root).unwrap();

        assert_eq!(index.matching("external").1, 0);

        fs::remove_dir_all(root).unwrap();
        fs::remove_dir_all(external).unwrap();
    }

    #[test]
    fn scan_limit_is_reported() {
        let root = temporary_folder();

        fs::write(root.join("A.md"), "").unwrap();
        fs::write(root.join("B.md"), "").unwrap();

        let index = SearchIndex::scan_with_limit(&root, 1).unwrap();

        assert!(index.truncated);

        fs::remove_dir_all(root).unwrap();
    }
}
