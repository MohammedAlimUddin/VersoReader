//! Checks GitHub for a newer release. Sends nothing about the user or their documents.

use crossbeam_channel::Receiver;

const LATEST_RELEASE_URL: &str = "https://github.com/MohammedAlimUddin/VersoReader/releases/latest";
pub const UPDATE_COMMAND: &str = "curl -fsSL https://raw.githubusercontent.com/MohammedAlimUddin/VersoReader/main/scripts/update.sh | bash";

/// Parses `v1.2.3` or `1.2.3`.
fn parse_version(s: &str) -> Option<[u32; 3]> {
    let mut parts = s.trim().trim_start_matches('v').split('.');
    let version = [
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
    ];
    parts.next().is_none().then_some(version)
}

/// Returns the release tag from the URL that "latest" redirects to, if it is newer than `current`.
fn newer_tag(final_url: &str, current: &str) -> Option<String> {
    let tag = final_url.trim().rsplit('/').next()?;
    (parse_version(tag)? > parse_version(current)?).then(|| tag.to_string())
}

/// Looks for a newer release in the background. The channel only receives something if there is
/// one; being offline or lacking `curl` is silently ignored.
pub fn check_for_update(ctx: egui::Context) -> Receiver<String> {
    let (tx, rx) = crossbeam_channel::bounded(1);
    std::thread::spawn(move || {
        let output = std::process::Command::new("curl")
            .args(["-fsSL", "-m", "15", "-o", "/dev/null"])
            .args(["-w", "%{url_effective}", LATEST_RELEASE_URL])
            .output();
        if let Ok(output) = output {
            let url = String::from_utf8_lossy(&output.stdout);
            if let Some(tag) = newer_tag(&url, env!("CARGO_PKG_VERSION")) {
                let _ = tx.send(tag);
                ctx.request_repaint();
            }
        }
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_newer_tag_compares_numerically() {
        let url = |tag: &str| format!("https://github.com/x/y/releases/tag/{tag}");
        assert_eq!(newer_tag(&url("v2.10.0"), "2.9.1"), Some("v2.10.0".into()));
        assert_eq!(newer_tag(&url("v2.3.0"), "2.3.0"), None);
        assert_eq!(newer_tag(&url("v2.2.9"), "2.3.0"), None);
        assert_eq!(newer_tag("https://github.com/x/y/releases", "2.3.0"), None);
    }
}
