use std::path::PathBuf;
use std::process::Command;

/// Launches a native Linux file chooser dialog to select one or more PDF files.
///
/// Uses the system's desktop environment file picker:
/// 1. `zenity` (standard on GNOME, Ubuntu, XFCE)
/// 2. `kdialog` (standard on KDE Plasma)
///
/// Returns the selected files, or nothing if dismissed, cancelled, or if neither tool is installed.
pub fn pick_pdf_files_native() -> Vec<PathBuf> {
    // 1. Try zenity (standard on Ubuntu & GNOME desktop)
    let zenity_res = Command::new("zenity")
        .arg("--file-selection")
        .arg("--multiple")
        .arg("--separator=\n")
        .arg("--title=Open PDF Document — Verso Reader")
        .arg("--file-filter=PDF files (*.pdf) | *.pdf *.PDF")
        .output();

    if let Ok(output) = zenity_res {
        if output.status.success() {
            let paths = parse_selection(&output.stdout);
            if !paths.is_empty() {
                return paths;
            }
        }
        // Exit code 1 indicates the user explicitly cancelled the dialog
        if output.status.code() == Some(1) {
            return Vec::new();
        }
    }

    // 2. Fallback to kdialog (standard on KDE Plasma)
    let kdialog_res = Command::new("kdialog")
        .arg("--multiple")
        .arg("--separate-output")
        .arg("--getopenfilename")
        .arg(".")
        .arg("*.pdf *.PDF | PDF files (*.pdf)")
        .arg("--title")
        .arg("Open PDF Document — Verso Reader")
        .output();

    if let Ok(output) = kdialog_res {
        if output.status.success() {
            let paths = parse_selection(&output.stdout);
            if !paths.is_empty() {
                return paths;
            }
        }
        if output.status.code() == Some(1) {
            return Vec::new();
        }
    }

    Vec::new()
}

/// Parses one path per line, keeping only existing files.
fn parse_selection(stdout: &[u8]) -> Vec<PathBuf> {
    String::from_utf8_lossy(stdout)
        .lines()
        .map(PathBuf::from)
        .filter(|p| p.is_file())
        .collect()
}
