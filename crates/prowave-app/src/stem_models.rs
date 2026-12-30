//! Descriptions of locally supplied stem separation models.
//!
//! This module is deliberately free of any network information: no download
//! URLs, no file sizes, no transfer speeds. The application only describes
//! what a user has to place into the model directory themselves, and what the
//! runtime expects to find there.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StemModelSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub stems: &'static [&'static str],
    pub onnx_opset: u32,
    pub expected_sha256: Option<&'static str>,
    pub notes: &'static str,
}

/// Honest catalogue of the model layouts the application knows how to load.
///
/// Every entry assumes the user has already obtained the model from its
/// upstream author and copied the `.onnx` file into the stem model directory.
/// Nothing here is fetched, mirrored or benchmarked by this program.
pub const CATALOG: &[StemModelSpec] = &[
    StemModelSpec {
        id: "local-4stem",
        name: "Local 4-stem model (user supplied)",
        stems: &["vocals", "drums", "bass", "other"],
        onnx_opset: 17,
        expected_sha256: None,
        notes: "Place a single exported .onnx file in the stem model directory. \
                The application does not download anything; the file must come \
                from the model author. Output order is fixed to the stem list.",
    },
    StemModelSpec {
        id: "local-4stem-lite",
        name: "Local 4-stem model, reduced graph (user supplied)",
        stems: &["vocals", "drums", "bass", "other"],
        onnx_opset: 15,
        expected_sha256: None,
        notes: "Same four outputs as the full model but exported with an older \
                opset for runtimes that do not support 17 yet. No checksum is \
                published here, so integrity is the user's responsibility.",
    },
];

/// Look up a catalogue entry by its stable identifier.
pub fn find_spec(id: &str) -> Option<&'static StemModelSpec> {
    CATALOG.iter().find(|spec| spec.id == id)
}

/// Directory where the user is expected to drop model files.
pub fn models_dir() -> Option<std::path::PathBuf> {
    crate::recent_files::config_dir().map(|d| d.join("stem-models"))
}

/// List every `.onnx` file directly inside `dir`, sorted by file name.
///
/// A missing directory, a permission error or a non-directory entry all yield
/// an empty result rather than an error, because the caller treats "no models"
/// as a normal state.
pub fn scan_models_in(dir: &std::path::Path) -> Vec<(String, std::path::PathBuf)> {
    let mut found: Vec<(String, std::path::PathBuf)> = Vec::new();

    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => return found,
    };

    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(_) => continue,
        };

        let path = entry.path();
        let is_file = match entry.file_type() {
            Ok(kind) => kind.is_file(),
            Err(_) => continue,
        };

        if !is_file {
            continue;
        }

        let ext = path.extension().and_then(|e| e.to_str());
        if ext != Some("onnx") {
            continue;
        }

        let name = match path.file_name().and_then(|n| n.to_str()) {
            Some(name) => name.to_string(),
            None => continue,
        };

        found.push((name, path));
    }

    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

/// Models currently present in the configured model directory.
pub fn find_installed_models() -> Vec<(String, std::path::PathBuf)> {
    match models_dir() {
        Some(dir) => scan_models_in(&dir),
        None => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let mut dir = std::env::temp_dir();
        dir.push(format!("prowave-stem-models-{}-{}", tag, std::process::id()));
        dir
    }

    #[test]
    fn catalog_is_populated() {
        assert!(!CATALOG.is_empty());
        for spec in CATALOG {
            assert_eq!(spec.stems.len(), 4);
            assert!(!spec.id.is_empty());
            assert!(!spec.name.is_empty());
        }
    }

    #[test]
    fn find_spec_returns_known_and_rejects_unknown() {
        assert!(find_spec("local-4stem").is_some());
        assert!(find_spec("local-4stem-lite").is_some());
        assert_eq!(
            find_spec("local-4stem").map(|s| s.onnx_opset),
            Some(17)
        );
        assert!(find_spec("does-not-exist").is_none());
        assert!(find_spec("").is_none());
        assert!(find_spec("LOCAL-4STEM").is_none());
    }

    #[test]
    fn scan_missing_directory_is_empty() {
        let dir = temp_dir("missing");
        let _ = std::fs::remove_dir_all(&dir);
        assert!(scan_models_in(&dir).is_empty());
    }

    #[test]
    fn scan_empty_directory_is_empty() {
        let dir = temp_dir("empty");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        assert!(scan_models_in(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn scan_filters_non_onnx_and_sorts() {
        let dir = temp_dir("mixed");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");

        std::fs::write(dir.join("b.onnx"), b"x").expect("write b.onnx");
        std::fs::write(dir.join("a.onnx"), b"x").expect("write a.onnx");
        std::fs::write(dir.join("notes.txt"), b"x").expect("write notes.txt");
        std::fs::create_dir_all(dir.join("sub.onnx")).expect("create dir named like a file");

        let found = scan_models_in(&dir);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].0, "a.onnx");
        assert_eq!(found[1].0, "b.onnx");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
