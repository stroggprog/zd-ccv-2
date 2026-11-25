//! Collecting the list of PNG files to display (PLAN.md, Input handling).
//!
//! Matches the original zd-ccv behavior: folders contribute only their
//! own direct `.png` entries; subfolders are not traversed.

use std::fs;
use std::path::{Path, PathBuf};

/// Collects PNG files from the given inputs. A file is considered only
/// if its extension is `.png` (case-insensitive). Folders contribute
/// only their direct `.png` entries; subfolders are not traversed.
/// Files with any other extension are ignored. The result is sorted and
/// de-duplicated for a stable order.
pub fn collect_png_files(inputs: &[PathBuf]) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for input in inputs {
        if input.is_dir() {
            let entries = match fs::read_dir(input) {
                Ok(entries) => entries,
                Err(e) => {
                    eprintln!("could not read folder {}: {e}", input.display());
                    continue;
                }
            };
            for entry in entries.flatten() {
                let child = entry.path();
                if child.is_file() && is_png(&child) {
                    files.push(child);
                }
            }
        } else if input.is_file() && is_png(input) {
            files.push(input.clone());
        }
    }
    files.sort();
    files.dedup();
    files
}

/// Collects the PNG files of a folder chosen in the folder picker.
pub fn folder_png_files(folder: &Path) -> Vec<PathBuf> {
    collect_png_files(std::slice::from_ref(&folder.to_path_buf()))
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
        let inputs = p(&["samples/mix/Arisa.aicc.png", "README.md", "docs/PLAN.md"]);
        let files = collect_png_files(&inputs);
        assert_eq!(files, p(&["samples/mix/Arisa.aicc.png"]));
    }

    #[test]
    fn samples_folder_direct_entries_only() {
        let files = collect_png_files(&p(&["samples/rin"]));
        assert!(files.len() >= 4, "expected the sample cards, got {files:?}");
        // Non-recursive: every hit is a direct child, and the .md file is
        // ignored.
        assert!(files
            .iter()
            .all(|f| f.parent() == Some(Path::new("samples/rin"))));
        assert!(files.iter().all(|f| is_png(f)));
    }

    #[test]
    fn folder_scan_is_not_recursive() {
        let root =
            std::env::temp_dir().join(format!("zd-ccv-scan-{}", std::process::id()));
        let sub = root.join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(root.join("top.png"), b"png").unwrap();
        std::fs::write(sub.join("nested.png"), b"png").unwrap();
        std::fs::write(root.join("other.webp"), b"RIFF").unwrap();

        let files = collect_png_files(std::slice::from_ref(&root));
        assert_eq!(
            files,
            vec![root.join("top.png")],
            "only direct .png entries of the folder are loaded"
        );

        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn extension_match_is_case_insensitive() {
        assert!(is_png(Path::new("x.PNG")));
        assert!(is_png(Path::new("x.pNg")));
        assert!(!is_png(Path::new("x.json")));
        assert!(!is_png(Path::new("png"))); // no extension
    }
}
