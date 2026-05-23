//! Parser for code_aster `.export` files.
//!
//! The `.export` file is a flat text format read by `as_run`/`run_aster`.
//! Each line starts with a keyword:
//!
//! - `P <name> <value>`         : a parameter (mode, memory, ncpus, ...).
//! - `F <kind> <filename> <D|R> <unit>` : a file. `D` means data (input),
//!   `R` means result (output).
//! - `A <name> <value>`         : argument forwarded to code_aster.
//!
//! For Qarnot submission, we only care about the input files (`D`), which
//! must be uploaded to the input bucket.
//!
//! Example:
//! ```text
//! P actions make_etude
//! P mode interactif
//! P mpi_nbcpu 8
//! F comm calcul.comm.py D 1
//! F med blade_mid.med    D 2
//! F mess output.mess     R 6
//! ```

use crate::manage::CaveError;
use std::path::{Path, PathBuf};

/// Extract the list of *input* (D) files referenced by an `.export` file.
///
/// Filenames are resolved relative to the directory containing the `.export`
/// file. The function fails if any referenced data file is missing on disk,
/// since uploading a partial dataset would lead to a runtime error on Qarnot.
///
/// # Arguments
/// * `export_path` - path to a code_aster `.export` file.
///
/// # Returns
/// A vector of absolute (or relative-to-CWD) paths pointing to every `D`
/// file declared in the export.
///
/// # Errors
/// - [`CaveError::FileNotFound`] when the `.export` itself or any referenced
///   data file is missing.
/// - [`CaveError::IoError`] on read failure.
/// - [`CaveError::CodeAsterError`] when a malformed `F` line is encountered.
pub fn parse_export_data_files(export_path: &Path) -> Result<Vec<PathBuf>, CaveError> {
    if !export_path.exists() {
        return Err(CaveError::FileNotFound(format!(
            "Export file not found: {}",
            export_path.display()
        )));
    }

    let content = std::fs::read_to_string(export_path)?;
    let export_dir = export_path.parent().unwrap_or_else(|| Path::new("."));
    let mut data_files = Vec::new();

    for (lineno, raw) in content.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if !line.starts_with("F ") {
            continue;
        }

        // F <type> <filename> <D|R> <unit>
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() < 4 {
            return Err(CaveError::CodeAsterError(format!(
                "Malformed F line {} in {}: '{}'",
                lineno + 1,
                export_path.display(),
                raw
            )));
        }

        let direction = parts[3];
        if direction != "D" {
            continue;
        }

        let filename = parts[2];
        let file_path = export_dir.join(filename);
        if !file_path.exists() {
            return Err(CaveError::FileNotFound(format!(
                "Data file '{}' referenced in {} not found at {}",
                filename,
                export_path.display(),
                file_path.display()
            )));
        }

        data_files.push(file_path);
    }

    Ok(data_files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::tempdir;

    fn write_file(dir: &Path, name: &str, content: &str) -> PathBuf {
        let path = dir.join(name);
        let mut f = std::fs::File::create(&path).unwrap();
        f.write_all(content.as_bytes()).unwrap();
        path
    }

    #[test]
    fn parse_extracts_only_d_files() {
        let dir = tempdir().unwrap();
        write_file(dir.path(), "calcul.comm.py", "# comm");
        write_file(dir.path(), "mesh.med", "binary");
        let export = write_file(
            dir.path(),
            "calcul.export",
            "P actions make_etude\n\
             P mode interactif\n\
             F comm calcul.comm.py D 1\n\
             F med mesh.med D 2\n\
             F mess output.mess R 6\n",
        );

        let files = parse_export_data_files(&export).expect("parse ok");
        assert_eq!(files.len(), 2);
        assert!(files.iter().any(|p| p.ends_with("calcul.comm.py")));
        assert!(files.iter().any(|p| p.ends_with("mesh.med")));
    }

    #[test]
    fn parse_fails_when_data_file_missing() {
        let dir = tempdir().unwrap();
        let export = write_file(dir.path(), "calcul.export", "F comm missing.comm.py D 1\n");
        assert!(parse_export_data_files(&export).is_err());
    }

    #[test]
    fn parse_skips_comments_and_empty_lines() {
        let dir = tempdir().unwrap();
        write_file(dir.path(), "calcul.comm.py", "");
        let export = write_file(
            dir.path(),
            "calcul.export",
            "# header comment\n\
             \n\
             P actions make_etude\n\
             F comm calcul.comm.py D 1\n",
        );
        let files = parse_export_data_files(&export).unwrap();
        assert_eq!(files.len(), 1);
    }

    #[test]
    fn parse_fails_on_missing_export() {
        let dir = tempdir().unwrap();
        let missing = dir.path().join("nope.export");
        assert!(parse_export_data_files(&missing).is_err());
    }
}
