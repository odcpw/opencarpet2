//! Player-reviewed issue drafts. Only game labels and counters belong in the URL.
use std::fmt::Write;
use std::path::Path;

#[derive(Default)]
pub(super) struct Report {
    pub engine_sample: bool,
    pub level: Option<String>,
    pub phase: String,
    pub tick: Option<u64>,
}

fn encode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(byte as char);
        } else {
            write!(out, "%{byte:02X}").unwrap();
        }
    }
    out
}

fn label(value: &str) -> &str {
    if !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
    {
        value
    } else {
        "unknown"
    }
}

impl Report {
    pub(super) fn draft(&self, visual: &str, message: &str) -> String {
        let repo = if self.engine_sample {
            "carpetengine"
        } else {
            "opencarpet2"
        };
        let level = label(self.level.as_deref().unwrap_or("menu"));
        let title = encode(&format!("[Bug] Desktop / {level}"));
        let details = format!(
            "## What happened\n{message}\n\n## Steps to reproduce\n1. \n\n## Expected behavior\n\n\n## Game details\n- Desktop (SDL), {} {}, {}\n- Level: {level}\n- Phase: {}\n- Graphics: {}",
            std::env::consts::OS,
            std::env::consts::ARCH,
            option_env!("OPENCARPET_VERSION").unwrap_or("development"),
            label(&self.phase),
            label(visual)
        );
        let mut url = format!(
            "https://github.com/odcpw/{repo}/issues/new?title={title}&body={}",
            encode(&details)
        );
        if let Some(tick) = self.tick {
            url.push_str(&encode(&format!("\n- Tick: {tick}")));
        }
        // Console input is capped at 256 UTF-8 bytes, even for pasted text.
        url
    }
}

fn directory() -> std::path::PathBuf {
    std::env::var_os("MC2_FEEDBACK_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| "private/playtest-feedback".into())
}

pub(super) fn open(url: &str) -> Result<String, String> {
    if super::sdl::open_url(url) {
        return Ok(
            "Review the public issue on GitHub. Sign in and click Create to file it.".into(),
        );
    }
    save_link(&directory(), url)
        .map_err(|e| format!("Could not open GitHub or save draft: {e}"))?;
    Err("Browser unavailable. Open issue-links.txt in Reports to finish on GitHub.".into())
}

#[cfg(not(target_arch = "wasm32"))]
mod review;
#[cfg(not(target_arch = "wasm32"))]
pub(super) use review::Review;

fn save_link(directory: &Path, url: &str) -> std::io::Result<()> {
    use std::io::Write;
    std::fs::create_dir_all(directory)?;
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(directory.join("issue-links.txt"))?;
    writeln!(file, "{url}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_keeps_console_text_in_body_and_private_paths_out() {
        let report = Report {
            level: Some("level.magic_carpet_2.night_spire".into()),
            tick: Some(0),
            phase: "playing".into(),
            ..Report::default()
        };
        let url = report.draft("classic", "Café + #2 &labels=test?");
        assert!(url.starts_with("https://github.com/odcpw/opencarpet2/issues/new?title="));
        assert_eq!(url.matches('&').count(), 1);
        assert!(url.contains("Caf%C3%A9%20%2B%20%232%20%26labels%3Dtest%3F"));
        assert!(
            url.contains("night_spire") && url.contains("classic") && url.contains("Tick%3A%200")
        );
        let report = Report {
            level: Some("/private/file".into()),
            ..report
        };
        assert!(!report.draft("classic", "").contains("private"));
        assert!(report.draft("classic", &"🌋".repeat(64)).len() < 1800);
        let sample = Report {
            engine_sample: true,
            ..report
        };
        assert!(
            sample
                .draft("classic", "")
                .contains("/carpetengine/issues/new?")
        );
    }

    #[test]
    fn offline_reports_preserve_both_drafts() {
        let path = std::env::temp_dir().join(format!("report-test-{}", std::process::id()));
        let url = Report::default().draft("classic", "menu");
        save_link(&path, &url).unwrap();
        save_link(&path, &url).unwrap();
        let file = path.join("issue-links.txt");
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            format!("{url}\n{url}\n")
        );
        std::fs::remove_file(file).unwrap();
        std::fs::remove_dir(path).unwrap();
    }
}
