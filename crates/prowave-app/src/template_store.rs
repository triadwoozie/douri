// SPDX-License-Identifier: GPL-3.0-or-later

//! Storage for project templates written to the user configuration directory.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Extension used for template files on disk.
const TEMPLATE_EXTENSION: &str = "douri";

/// Name used when a template cannot be derived from the user supplied text.
const DEFAULT_TEMPLATE_NAME: &str = "Untitled Template";

/// Directory holding saved templates, or `None` when the config directory is unavailable.
pub fn templates_dir() -> Option<PathBuf> {
    crate::recent_files::config_dir().map(|dir| dir.join("templates"))
}

/// Reduce an arbitrary string to a filesystem friendly template name.
///
/// Only ASCII alphanumeric characters, hyphens and underscores are preserved.
/// Everything else, including whitespace, is replaced with an underscore. The
/// result is trimmed of leading and trailing underscores and periods, falling
/// back to [`DEFAULT_TEMPLATE_NAME`] when nothing usable remains.
pub fn sanitize_template_name(raw: &str) -> String {
    let mut cleaned = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            cleaned.push(ch);
        } else {
            cleaned.push('_');
        }
    }
    let trimmed = cleaned.trim_matches(|c: char| c == '_' || c == '.');
    if trimmed.is_empty() {
        String::from(DEFAULT_TEMPLATE_NAME)
    } else {
        trimmed.to_string()
    }
}

/// Write `data` into `dir` as `<sanitized name>.douri`, creating `dir` when missing.
///
/// Returns the full path of the written file.
pub fn save_template_bytes(dir: &Path, name: &str, data: &[u8]) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let path = dir.join(sanitize_template_name(name)).with_extension(TEMPLATE_EXTENSION);
    fs::write(&path, data)?;
    Ok(path)
}

/// List every template in `dir` as `(stem, path)` pairs sorted case insensitively.
///
/// Entries that are not regular files, or that cannot be read, are skipped.
pub fn list_templates_in(dir: &Path) -> Vec<(String, PathBuf)> {
    let mut entries: Vec<(String, PathBuf)> = Vec::new();
    let read = match fs::read_dir(dir) {
        Ok(read) => read,
        Err(_) => return entries,
    };
    for entry in read.flatten() {
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some(TEMPLATE_EXTENSION) {
            continue;
        }
        if !path.is_file() {
            continue;
        }
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        entries.push((stem.to_string(), path));
    }
    entries.sort_by(|a, b| {
        let ord = a.0.to_lowercase().cmp(&b.0.to_lowercase());
        if ord == std::cmp::Ordering::Equal {
            a.1.cmp(&b.1)
        } else {
            ord
        }
    });
    entries
}

/// Remove a template file, ignoring the case where it is already gone.
///
/// Only removes files whose canonical parent matches `allowed_dir`, preventing accidental
/// deletion outside the templates directory.
pub fn delete_template_in(allowed_dir: &Path, path: &Path) -> io::Result<()> {
    let dir_canon = fs::canonicalize(allowed_dir).unwrap_or_else(|_| allowed_dir.to_path_buf());
    let path_canon = match fs::canonicalize(path) {
        Ok(p) => p,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err),
    };
    if path_canon.parent() != Some(dir_canon.as_path()) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "template path is outside the templates directory",
        ));
    }
    delete_template(&path_canon)
}

/// Remove a template file, ignoring the case where it is already gone.
pub fn delete_template(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(tag: &str) -> Self {
            let unique = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "prowave_template_store_{}_{}_{}",
                tag,
                std::process::id(),
                unique
            ));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).expect("temp dir creation");
            TempDir { path }
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn sanitize_keeps_allowed_characters() {
        assert_eq!(sanitize_template_name("Kick-Drum_01"), "Kick-Drum_01");
        assert_eq!(sanitize_template_name("  Kick-Drum_01  "), "Kick-Drum_01");
    }

    #[test]
    fn sanitize_replaces_disallowed_characters() {
        assert_eq!(sanitize_template_name("my template"), "my_template");
        assert_eq!(sanitize_template_name("a/b\\c"), "a_b_c");
        assert_eq!(sanitize_template_name("café"), "caf");
    }

    #[test]
    fn sanitize_falls_back_to_default() {
        assert_eq!(sanitize_template_name(""), "Untitled Template");
        assert_eq!(sanitize_template_name("   "), "Untitled Template");
        assert_eq!(sanitize_template_name("___"), "Untitled Template");
        assert_eq!(sanitize_template_name("..."), "Untitled Template");
    }

    #[test]
    fn save_writes_extension_and_creates_directory() {
        let temp = TempDir::new("save");
        let nested = temp.path().join("nested").join("deeper");
        let written = save_template_bytes(&nested, "My Template", b"payload").expect("save");
        assert_eq!(
            written,
            nested.join("My_Template.douri")
        );
        assert_eq!(fs::read(&written).expect("read"), b"payload");
    }

    #[test]
    fn list_sorts_case_insensitively_and_filters() {
        let temp = TempDir::new("list");
        let dir = temp.path();
        save_template_bytes(dir, "alpha", b"1").expect("save alpha");
        save_template_bytes(dir, "Beta", b"2").expect("save beta");
        save_template_bytes(dir, "gamma", b"3").expect("save gamma");
        fs::write(dir.join("notes.txt"), b"ignored").expect("write noise");

        let listed = list_templates_in(dir);
        let stems: Vec<&str> = listed.iter().map(|(stem, _)| stem.as_str()).collect();
        assert_eq!(stems, vec!["alpha", "Beta", "gamma"]);
        assert!(listed[0].1.starts_with(dir));
    }

    #[test]
    fn list_missing_directory_is_empty() {
        let temp = TempDir::new("missing");
        let listed = list_templates_in(&temp.path().join("nope"));
        assert!(listed.is_empty());
    }

    #[test]
    fn delete_removes_file_and_tolerates_absence() {
        let temp = TempDir::new("delete");
        let path = save_template_bytes(temp.path(), "Temp", b"data").expect("save");
        assert!(path.exists());
        delete_template(&path).expect("delete");
        assert!(!path.exists());
        delete_template(&path).expect("delete twice");
    }
}
