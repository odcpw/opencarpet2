//! Local, serialized playtest feedback storage.
use crate::leaderboard::player_name;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    fs::{self, OpenOptions},
    io::{self, BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

const MAX_SCREENSHOT_BYTES: usize = 5 * 512 * 1024;
const SCREENSHOT_BRANCH: &str = "playtest-screenshots";
static GITHUB_UPLOAD_LOCK: Mutex<()> = Mutex::new(());

#[derive(Deserialize)]
pub(crate) struct Submission {
    #[serde(default)]
    author: String,
    #[serde(default)]
    category: String,
    title: String,
    description: String,
    #[serde(default)]
    context: Value,
    #[serde(default)]
    screenshot_data_url: Option<String>,
}
#[derive(Serialize, Deserialize)]
pub(crate) struct Report {
    id: String,
    timestamp_unix: u64,
    source: String,
    author: String,
    category: String,
    title: String,
    description: String,
    context: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    screenshot_file: Option<String>,
}

fn base64_decode(input: &str, max_bytes: usize) -> Result<Vec<u8>, &'static str> {
    let mut out = Vec::with_capacity((input.len() / 4).saturating_mul(3).min(max_bytes));
    let mut bits = 0_u32;
    let mut count = 0_u8;
    let mut pad_seen = false;
    let mut non_ws = 0_usize;
    for byte in input.bytes() {
        if matches!(byte, b'\r' | b'\n' | b' ' | b'\t') {
            continue;
        }
        non_ws += 1;
        if byte == b'=' {
            pad_seen = true;
            continue;
        }
        if pad_seen {
            return Err("invalid base64 padding");
        }
        let val = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return Err("invalid base64 character"),
        };
        bits = (bits << 6) | u32::from(val);
        count += 6;
        if count >= 8 {
            count -= 8;
            if out.len() >= max_bytes {
                return Err("screenshot exceeds maximum size");
            }
            let decoded = u8::try_from((bits >> count) & 0xff).map_err(|_| "base64 error")?;
            out.push(decoded);
            bits &= (1_u32 << count) - 1;
        }
    }
    if non_ws == 0 || non_ws % 4 == 1 {
        return Err("invalid base64 length");
    }
    Ok(out)
}

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = usize::from(chunk[0]);
        let b1 = usize::from(*chunk.get(1).unwrap_or(&0));
        let b2 = usize::from(*chunk.get(2).unwrap_or(&0));
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(char::from(TABLE[(triple >> 18) & 0x3f]));
        out.push(char::from(TABLE[(triple >> 12) & 0x3f]));
        out.push(if chunk.len() > 1 {
            char::from(TABLE[(triple >> 6) & 0x3f])
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            char::from(TABLE[triple & 0x3f])
        } else {
            '='
        });
    }
    out
}

fn decode_screenshot_data_url(data_url: &str) -> Result<(&'static str, Vec<u8>), &'static str> {
    let (ext, b64) = if let Some(rest) = data_url
        .strip_prefix("data:image/jpeg;base64,")
        .or_else(|| data_url.strip_prefix("data:image/jpg;base64,"))
    {
        ("jpg", rest)
    } else if let Some(rest) = data_url.strip_prefix("data:image/png;base64,") {
        ("png", rest)
    } else {
        return Err("screenshot must be a JPEG or PNG data URL");
    };
    let bytes = base64_decode(b64, MAX_SCREENSHOT_BYTES)?;
    if bytes.is_empty() {
        return Err("screenshot is empty");
    }
    let valid_magic = match ext {
        "jpg" => bytes.starts_with(&[0xff, 0xd8, 0xff]),
        "png" => bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]),
        _ => false,
    };
    if !valid_magic {
        return Err("screenshot bytes do not match declared image type");
    }
    Ok((ext, bytes))
}

pub(crate) fn is_valid_screenshot_filename(filename: &str) -> bool {
    let Some(rest) = filename.strip_prefix("fb-") else {
        return false;
    };
    let Some((digits, ext)) = rest.split_once('.') else {
        return false;
    };
    !digits.is_empty()
        && digits.len() <= 20
        && digits.bytes().all(|b| b.is_ascii_digit())
        && matches!(ext, "jpg" | "png")
}

pub(crate) fn read_screenshot(dir: &Path, filename: &str) -> Option<(&'static str, Vec<u8>)> {
    if !is_valid_screenshot_filename(filename) {
        return None;
    }
    let mime = if Path::new(filename)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
    {
        "image/png"
    } else {
        "image/jpeg"
    };
    let bytes = fs::read(dir.join("screenshots").join(filename)).ok()?;
    Some((mime, bytes))
}

impl Submission {
    pub(crate) fn validate(&self) -> Result<(), &'static str> {
        if self.title.trim().is_empty() || self.description.trim().is_empty() {
            return Err("title and description are required");
        }
        if self.title.len() > 200
            || self.description.len() > 16000
            || self.author.len() > 100
            || self.category.len() > 100
        {
            return Err("feedback field too long");
        }
        let author = self.author.trim();
        if !author.is_empty() && player_name(author).is_none() {
            return Err("invalid feedback author");
        }
        if let Some(url) = self
            .screenshot_data_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let _ = decode_screenshot_data_url(url)?;
        }
        Ok(())
    }
}
pub(crate) fn list(dir: &Path) -> io::Result<Vec<Value>> {
    let file = match fs::File::open(dir.join("feedback.jsonl")) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut latest = VecDeque::new();
    for line in BufReader::new(file).lines() {
        let line = line?;
        if let Ok(value) = serde_json::from_str::<Value>(&line) {
            if latest.len() == 100 {
                latest.pop_front();
            }
            latest.push_back(value);
        }
    }
    Ok(latest.into_iter().rev().collect())
}
pub(crate) fn save(dir: &Path, submission: Submission) -> io::Result<Report> {
    fs::create_dir_all(dir)?;
    let path = dir.join("feedback.jsonl");
    let mut max_id = 0_u64;
    if let Ok(file) = fs::File::open(&path) {
        for line in BufReader::new(file).lines() {
            let line = line?;
            if let Ok(value) = serde_json::from_str::<Value>(&line) {
                let n = value["id"]
                    .as_str()
                    .and_then(|id| id.strip_prefix("fb-"))
                    .and_then(|n| n.parse::<u64>().ok())
                    .unwrap_or(0);
                max_id = max_id.max(n);
            }
        }
    }
    let id = format!("fb-{:04}", max_id.saturating_add(1));
    let screenshot_file = if let Some(url) = submission
        .screenshot_data_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let (ext, bytes) = decode_screenshot_data_url(url)
            .map_err(|msg| io::Error::new(io::ErrorKind::InvalidInput, msg))?;
        let filename = format!("{id}.{ext}");
        let shots_dir = dir.join("screenshots");
        fs::create_dir_all(&shots_dir)?;
        fs::write(shots_dir.join(&filename), bytes)?;
        Some(filename)
    } else {
        None
    };
    let report = Report {
        id,
        timestamp_unix: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs(),
        source: "browser".into(),
        author: if submission.author.trim().is_empty() {
            "player".into()
        } else {
            submission.author.trim().into()
        },
        category: if submission.category.trim().is_empty() {
            "bug".into()
        } else {
            submission.category.trim().into()
        },
        title: submission.title.trim().into(),
        description: submission.description.trim().into(),
        context: submission.context,
        screenshot_file,
    };
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    let mut bytes = serde_json::to_vec(&report)?;
    bytes.push(b'\n');
    file.write_all(&bytes)?;
    Ok(report)
}
pub(crate) fn id(report: &Report) -> &str {
    &report.id
}

impl Report {
    pub(crate) fn author(&self) -> &str {
        &self.author
    }
}

fn format_issue_body(
    description: &str,
    author: &str,
    report_id: &str,
    context: &str,
    screenshot_section: Option<&str>,
) -> String {
    match screenshot_section {
        Some(section) => format!(
            "{description}\n\n{section}\n\nAuthor: {author}\nReport: {report_id}\n\n### Context\n\n````json\n{context}\n````"
        ),
        None => format!(
            "{description}\n\nAuthor: {author}\nReport: {report_id}\n\n### Context\n\n````json\n{context}\n````"
        ),
    }
}

fn gh_api_json(method: &str, endpoint: &str, payload: &Value) -> Result<Value, String> {
    let mut child = Command::new("gh")
        .args(["api", "--method", method, endpoint, "--input", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("could not start gh api: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        let bytes = serde_json::to_vec(payload).map_err(|e| e.to_string())?;
        stdin
            .write_all(&bytes)
            .map_err(|e| format!("failed writing gh api stdin: {e}"))?;
    }
    let output = child
        .wait_with_output()
        .map_err(|e| format!("gh api wait failed: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("gh api {method} {endpoint} failed: {stderr}"));
    }
    serde_json::from_slice(&output.stdout).map_err(|e| format!("invalid gh api JSON: {e}"))
}

fn ensure_screenshot_branch(repo: &str) -> Result<(), String> {
    let check = Command::new("gh")
        .args([
            "api",
            &format!("repos/{repo}/git/ref/heads/{SCREENSHOT_BRANCH}"),
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("could not start gh api: {e}"))?;
    if check.success() {
        return Ok(());
    }
    let blob = gh_api_json(
        "POST",
        &format!("repos/{repo}/git/blobs"),
        &json!({
            "content": "Auto-uploaded screenshots for playtest bug reports.\n",
            "encoding": "utf-8",
        }),
    )?;
    let blob_sha = blob["sha"]
        .as_str()
        .ok_or_else(|| "missing blob sha".to_owned())?;
    let tree = gh_api_json(
        "POST",
        &format!("repos/{repo}/git/trees"),
        &json!({
            "tree": [{
                "path": "README.md",
                "mode": "100644",
                "type": "blob",
                "sha": blob_sha,
            }]
        }),
    )?;
    let tree_sha = tree["sha"]
        .as_str()
        .ok_or_else(|| "missing tree sha".to_owned())?;
    let commit = gh_api_json(
        "POST",
        &format!("repos/{repo}/git/commits"),
        &json!({
            "message": "Initialize playtest-screenshots branch",
            "tree": tree_sha,
            "parents": [],
        }),
    )?;
    let commit_sha = commit["sha"]
        .as_str()
        .ok_or_else(|| "missing commit sha".to_owned())?;
    let _ = gh_api_json(
        "POST",
        &format!("repos/{repo}/git/refs"),
        &json!({
            "ref": format!("refs/heads/{SCREENSHOT_BRANCH}"),
            "sha": commit_sha,
        }),
    );
    Ok(())
}

fn upload_screenshot_to_branch(
    repo: &str,
    shot_path: &Path,
    remote_name: &str,
    report_id: &str,
) -> Result<String, String> {
    let _guard = GITHUB_UPLOAD_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    ensure_screenshot_branch(repo)?;
    let bytes = fs::read(shot_path).map_err(|e| format!("could not read screenshot: {e}"))?;
    let encoded = base64_encode(&bytes);
    let _ = gh_api_json(
        "PUT",
        &format!("repos/{repo}/contents/screenshots/{remote_name}"),
        &json!({
            "message": format!("Upload playtest screenshot {report_id}"),
            "content": encoded,
            "branch": SCREENSHOT_BRANCH,
        }),
    )?;
    Ok(format!(
        "https://github.com/{repo}/blob/{SCREENSHOT_BRANCH}/screenshots/{remote_name}?raw=true"
    ))
}

fn create_plain_issue(repo: &str, title: &str, body: &str) {
    match Command::new("gh")
        .args([
            "issue", "create", "--repo", repo, "--title", title, "--body", body,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
    {
        Ok(output) if output.status.success() => eprintln!("feedback: GitHub issue created"),
        Ok(output) => {
            let stderr = String::from_utf8_lossy(&output.stderr);
            eprintln!(
                "feedback: GitHub issue creation failed ({}): {}",
                output.status,
                stderr.trim()
            );
        }
        Err(e) => eprintln!("feedback: could not start gh: {e}"),
    }
}

fn try_attach_issue(
    repo: &str,
    shots_dir: &Path,
    filename: &str,
    title: &str,
    base_body: &str,
    remote_name: &str,
    report_id: &str,
) -> Option<bool> {
    let attach_arg = format!("{filename}#Screenshot");
    match Command::new("gh")
        .current_dir(shots_dir)
        .args([
            "issue",
            "create",
            "--repo",
            repo,
            "--title",
            title,
            "--body",
            base_body,
            "--attach",
            &attach_arg,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
    {
        Ok(output) if output.status.success() => {
            eprintln!("feedback: GitHub issue created with screenshot attachment");
            Some(true)
        }
        Ok(output) => {
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            if let Some(issue_url) = stdout
                .lines()
                .map(str::trim)
                .find(|l| l.starts_with("https://"))
            {
                eprintln!(
                    "feedback: issue created ({issue_url}) but --attach failed: {}; trying branch upload",
                    stderr.trim()
                );
                let shot_path = shots_dir.join(filename);
                if let Ok(url) =
                    upload_screenshot_to_branch(repo, &shot_path, remote_name, report_id)
                {
                    let comment = format!("### Screenshot\n\n![Screenshot]({url})");
                    let _ = Command::new("gh")
                        .args(["issue", "comment", issue_url, "--body", &comment])
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .status();
                }
                return Some(true);
            }
            eprintln!(
                "feedback: gh --attach unavailable or failed ({}); falling back to branch upload",
                stderr.trim()
            );
            Some(false)
        }
        Err(e) => {
            eprintln!("feedback: could not start gh: {e}");
            None
        }
    }
}

pub(crate) fn queue_issue(repo: String, feedback_dir: PathBuf, report: &Report) {
    let title = format!(
        "[Playtest/{}] {}",
        report.category.replace(['\r', '\n'], " "),
        report.title.replace(['\r', '\n'], " ")
    );
    let context = serde_json::to_string_pretty(&report.context).unwrap_or_else(|_| "null".into());
    let description = report.description.clone();
    let author = report.author.clone();
    let report_id = report.id.clone();
    let timestamp_unix = report.timestamp_unix;
    let screenshot_file = report.screenshot_file.clone();
    std::thread::spawn(move || {
        let base_body = format_issue_body(&description, &author, &report_id, &context, None);
        if let Some(filename) = screenshot_file {
            let shots_dir = feedback_dir.join("screenshots");
            let shot_path = shots_dir.join(&filename);
            if shot_path.is_file() {
                let remote_name = format!("{timestamp_unix}-{filename}");
                match try_attach_issue(
                    &repo,
                    &shots_dir,
                    &filename,
                    &title,
                    &base_body,
                    &remote_name,
                    &report_id,
                ) {
                    Some(true) | None => return,
                    Some(false) => {}
                }
                let section = match upload_screenshot_to_branch(
                    &repo,
                    &shot_path,
                    &remote_name,
                    &report_id,
                ) {
                    Ok(url) => format!("### Screenshot\n\n![Screenshot]({url})"),
                    Err(err) => {
                        eprintln!("feedback: screenshot upload failed: {err}");
                        format!(
                            "### Screenshot\n\n_Screenshot upload failed; saved locally as `screenshots/{filename}` (report `{report_id}`)._"
                        )
                    }
                };
                let body =
                    format_issue_body(&description, &author, &report_id, &context, Some(&section));
                create_plain_issue(&repo, &title, &body);
                return;
            }
        }
        create_plain_issue(&repo, &title, &base_body);
    });
}
pub(crate) fn saved(report: &Report, queued: bool) -> Value {
    let mut payload = json!({
        "ok": true,
        "id": id(report),
        "saved": true,
        "github_queued": queued,
    });
    if let Some(file) = &report.screenshot_file {
        payload["screenshot_file"] = json!(file);
        payload["screenshot_url"] = json!(format!("/api/feedback/screenshots/{file}"));
    }
    payload
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_jpeg_data_url() -> String {
        let bytes = [
            0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00, 0xff, 0xd9,
        ];
        format!("data:image/jpeg;base64,{}", base64_encode(&bytes))
    }

    fn sample_png_data_url() -> String {
        let bytes = [
            0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x00,
        ];
        format!("data:image/png;base64,{}", base64_encode(&bytes))
    }

    #[test]
    fn persists_and_lists_newest_first() {
        let dir = std::env::temp_dir().join(format!(
            "lobby-feedback-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let input = || {
            serde_json::from_value::<Submission>(json!({"title":"Test","description":"Details"}))
                .unwrap()
        };
        assert_eq!(id(&save(&dir, input()).unwrap()), "fb-0001");
        assert_eq!(id(&save(&dir, input()).unwrap()), "fb-0002");
        assert_eq!(list(&dir).unwrap()[0]["id"], "fb-0002");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn decodes_and_saves_screenshots_without_dumping_base64_to_jsonl() {
        let dir = std::env::temp_dir().join(format!(
            "lobby-feedback-shots-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = fs::remove_dir_all(&dir);

        let jpg_sub: Submission = serde_json::from_value(json!({
            "title": "Visual glitch",
            "description": "Sky flickers",
            "screenshot_data_url": sample_jpeg_data_url(),
        }))
        .unwrap();
        jpg_sub.validate().unwrap();
        let report1 = save(&dir, jpg_sub).unwrap();
        assert_eq!(report1.screenshot_file.as_deref(), Some("fb-0001.jpg"));
        let (mime, bytes) = read_screenshot(&dir, "fb-0001.jpg").unwrap();
        assert_eq!(mime, "image/jpeg");
        assert!(bytes.starts_with(&[0xff, 0xd8, 0xff]));

        let png_sub: Submission = serde_json::from_value(json!({
            "title": "HUD clipping",
            "description": "Mana bar clipped",
            "screenshot_data_url": sample_png_data_url(),
        }))
        .unwrap();
        png_sub.validate().unwrap();
        let report2 = save(&dir, png_sub).unwrap();
        assert_eq!(report2.screenshot_file.as_deref(), Some("fb-0002.png"));
        let (mime, bytes) = read_screenshot(&dir, "fb-0002.png").unwrap();
        assert_eq!(mime, "image/png");
        assert!(bytes.starts_with(&[0x89, b'P', b'N', b'G']));

        let jsonl = fs::read_to_string(dir.join("feedback.jsonl")).unwrap();
        assert!(!jsonl.contains("data:image/"));
        assert!(!jsonl.contains("screenshot_data_url"));
        assert!(jsonl.contains("\"screenshot_file\":\"fb-0001.jpg\""));
        assert!(jsonl.contains("\"screenshot_file\":\"fb-0002.png\""));

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rejects_invalid_screenshots_and_path_traversal() {
        let bad_prefix: Submission = serde_json::from_value(json!({
            "title": "Bad",
            "description": "Type",
            "screenshot_data_url": "data:image/svg+xml;base64,PHN2Zz4=",
        }))
        .unwrap();
        assert!(bad_prefix.validate().is_err());

        let bad_magic: Submission = serde_json::from_value(json!({
            "title": "Bad",
            "description": "Magic",
            "screenshot_data_url": format!("data:image/jpeg;base64,{}", base64_encode(b"not a jpeg")),
        }))
        .unwrap();
        assert!(bad_magic.validate().is_err());

        let oversized = vec![0xff_u8; MAX_SCREENSHOT_BYTES + 16];
        let mut oversized_jpg = vec![0xff, 0xd8, 0xff];
        oversized_jpg.extend_from_slice(&oversized);
        let too_big: Submission = serde_json::from_value(json!({
            "title": "Huge",
            "description": "Too big",
            "screenshot_data_url": format!("data:image/jpeg;base64,{}", base64_encode(&oversized_jpg)),
        }))
        .unwrap();
        assert!(too_big.validate().is_err());

        for bad_name in [
            "../feedback.jsonl",
            "..\\fb-0001.jpg",
            "fb-0001.svg",
            "fb-0001.jpg/extra",
            "fb-.jpg",
            "other-0001.jpg",
            "fb-0001.png\0.jpg",
            "fb-123456789012345678901.jpg",
        ] {
            assert!(!is_valid_screenshot_filename(bad_name), "{bad_name}");
        }
        assert!(is_valid_screenshot_filename("fb-0001.jpg"));
        assert!(is_valid_screenshot_filename("fb-99999.png"));
    }

    #[test]
    fn base64_roundtrip() {
        for input in [b"".as_slice(), b"a", b"ab", b"abc", b"hello world! 12345"] {
            let encoded = base64_encode(input);
            if input.is_empty() {
                assert_eq!(encoded, "");
            } else {
                assert_eq!(base64_decode(&encoded, 1024).unwrap(), input);
            }
        }
    }
}
