//! Collecting the list of PNG files to display (PLAN.md, Input handling).

use std::fs;
use std::path::{Path, PathBuf};

/// Collects PNG files from the given inputs. A file is considered only
/// if its extension is `.png` (case-insensitive); folders are scanned
/// recursively for `.png` files. Files with any other extension are
/// ignored. The result is sorted and de-duplicated for a stable order.
pub fn collect_png_files(inputs: &[PathBuf]) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for input in inputs {
        if input.is_dir() {
            collect_dir(input, &mut files);
        } else if is_png(input) {
            files.push(input.clone());
        }
    }
    files.sort();
    files.dedup();
    files
}

/// Collects the PNG files of a folder chosen in the folder picker.
pub fn folder_png_files(folder: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    collect_dir(folder, &mut files);
    files.sort();
    files.dedup();
    files
}

fn collect_dir(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_dir(&path, out);
        } else if is_png(&path) {
            out.push(path);
        }
    }
}

fn is_png(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("png"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn p(paths: &[&str]) -> Vec<PathBuf> {
        paths.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn png_files_kept_other_extensions_ignored() {
        let inputs = p(&["samples/Arisa.aicc.png", "README.md", "docs/PLAN.md"]);
        let files = collect_png_files(&inputs);
        assert_eq!(files, p(&["samples/Arisa.aicc.png"]));
    }

    #[test]
    fn samples_folder_scanned_recursively() {
        let files = collect_png_files(&p(&["samples"]));
        assert!(files.len() >= 5, "expected the sample cards, got {files:?}");
        assert!(files.iter().all(|f| is_png(f)));
    }

    #[test]
    fn extension_match_is_case_insensitive() {
        assert!(is_png(Path::new("x.PNG")));
        assert!(is_png(Path::new("x.pNg")));
        assert!(!is_png(Path::new("x.json")));
        assert!(!is_png(Path::new("png"))); // no extension
    }
}
