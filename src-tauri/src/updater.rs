//! Keeps yt-dlp current. Platforms change often and old versions stop
//! working, so LOADO looks for a new one once a day, and right away when a
//! download fails in a way a newer version might fix.
//!
//! LOADO uses the variant of yt-dlp that is a folder: it starts three times
//! faster than the single file, which unpacks itself at every start. That
//! variant can't update itself, so LOADO does it: every version gets a folder
//! of its own, and running downloads simply finish with the one they have.

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::error::AppError;
use crate::process::ProcessTree;
use crate::store;
use crate::tools::{self, Tools, Version};
use crate::ytdlp;

const RELEASES: &str = "https://github.com/yt-dlp/yt-dlp/releases";
const ARCHIVE: &str = "yt-dlp_win.zip";
const SUMS: &str = "SHA2-256SUMS";
const CHECK_INTERVAL_MS: u64 = 24 * 60 * 60 * 1000;
/// How often a running LOADO looks whether the daily check is due.
const LOOP_INTERVAL: Duration = Duration::from_secs(30 * 60);
/// Failing downloads trigger at most one check in this time.
const HEAL_INTERVAL: Duration = Duration::from_secs(30 * 60);
const LAST_CHECK_FILE: &str = "last-check.json";

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateResult {
    pub version: Option<String>,
    pub updated: bool,
}

/// Counts the updates since LOADO started.
static UPDATES: AtomicU64 = AtomicU64::new(0);
/// Only one update at a time.
static UPDATING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub fn updates_so_far() -> u64 {
    UPDATES.load(Ordering::SeqCst)
}

/// Checks daily for as long as LOADO runs (it may stay open for weeks).
pub async fn background_loop(tools: Tools) {
    loop {
        background_check(&tools).await;
        tokio::time::sleep(LOOP_INTERVAL).await;
    }
}

/// After a failed download: gets a newer yt-dlp if there is one. True if
/// yt-dlp changed since `seen` (see `updates_so_far`), so that trying again
/// makes sense.
pub async fn heal(tools: Tools, seen: u64) -> bool {
    static LAST: tokio::sync::Mutex<Option<Instant>> = tokio::sync::Mutex::const_new(None);
    let mut last = LAST.lock().await;
    if updates_so_far() != seen {
        return true; // another failing download already did it
    }
    if last.is_some_and(|t| t.elapsed() < HEAL_INTERVAL) {
        return false;
    }
    *last = Some(Instant::now());
    update_now(&tools).await.is_ok_and(|r| r.updated)
}

/// Does nothing if the last check was less than a day ago.
async fn background_check(tools: &Tools) {
    let last: Option<u64> = store::read_json(&tools.tools_dir.join(LAST_CHECK_FILE));
    if last.is_some_and(|t| now_ms().saturating_sub(t) < CHECK_INTERVAL_MS) {
        return;
    }
    match update_now(tools).await {
        Ok(r) if r.updated => eprintln!("[loado] yt-dlp updated to {:?}", r.version),
        Ok(_) => {}
        Err(e) => eprintln!("[loado] yt-dlp update check failed: {e}"),
    }
}

/// Looks for a newer version and switches to it.
pub async fn update_now(tools: &Tools) -> Result<UpdateResult, AppError> {
    let _guard = UPDATING.lock().await;
    let current = tools.yt_dlp_version();
    let latest = latest().await?;
    let updated = current.as_ref().is_none_or(|c| latest > *c);
    if updated {
        install(tools, &latest).await?;
        UPDATES.fetch_add(1, Ordering::SeqCst);
    }
    let _ = store::write_json(&tools.tools_dir.join(LAST_CHECK_FILE), &now_ms());
    Ok(UpdateResult { version: tools.yt_dlp_version().map(|v| v.to_string()), updated })
}

/// Runs one of the programs that come with Windows.
async fn windows_tool(name: &str, args: &[&str], limit: Duration) -> Result<Vec<u8>, AppError> {
    let system = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let mut cmd = ytdlp::quiet_command(&Path::new(&system).join("System32").join(tools::exe(name)));
    cmd.args(args);
    let child = cmd.spawn()?;
    let _tree = ProcessTree::attach(&child)?;
    let out = tokio::time::timeout(limit, child.wait_with_output()).await.map_err(|_| AppError::Timeout)??;
    if out.status.success() { Ok(out.stdout) } else { Err(AppError::Internal(format!("{name}: {}", String::from_utf8_lossy(&out.stderr).trim()))) }
}

async fn curl(args: &[&str], limit: u64) -> Result<Vec<u8>, AppError> {
    // Tests bring their own server.
    let only = if cfg!(debug_assertions) { "=https,http" } else { "=https" };
    let mut all = vec!["--fail", "--silent", "--show-error", "--proto", only, "--proto-redir", only, "--connect-timeout", "20", "--retry", "2"];
    all.extend(args);
    windows_tool("curl", &all, Duration::from_secs(limit)).await
}

/// GitHub forwards "latest" to the page of the newest version.
pub async fn latest_tag(releases: &str) -> Result<String, AppError> {
    let page = curl(&["--head", "--output", "NUL", "--write-out", "%{redirect_url}", &format!("{releases}/latest")], 60).await?;
    let page = String::from_utf8_lossy(&page);
    page.trim().rsplit_once("/tag/").map(|(_, tag)| tag.to_string()).ok_or_else(|| AppError::Internal(format!("Neueste Version unbekannt ({page})")))
}

async fn latest() -> Result<Version, AppError> {
    let tag = latest_tag(RELEASES).await?;
    Version::parse(&tag).ok_or_else(|| AppError::Internal(format!("yt-dlp: neueste Version unbekannt ({tag})")))
}

/// Downloads a file of a release and compares it with the release's list of
/// checksums.
pub async fn fetch_checked(release: &str, name: &str, sums: &str, to: &Path) -> Result<(), AppError> {
    let (file, url, sums) = (to.to_string_lossy(), format!("{release}/{name}"), format!("{release}/{sums}"));
    let (get_sums, get_file) = (["--location", &sums], ["--location", "--output", &file, &url]);
    let (sums, _) = tokio::try_join!(curl(&get_sums, 60), curl(&get_file, 1800))?;
    verify(&tokio::fs::read(to).await?, name, &String::from_utf8_lossy(&sums))
}

/// Downloads a version, checks it and only then switches to it.
async fn install(tools: &Tools, version: &Version) -> Result<(), AppError> {
    let new = tools.tools_dir.join("new");
    let _ = tokio::fs::remove_dir_all(&new).await;
    tokio::fs::create_dir_all(&new).await?;
    let result = async {
        let archive = new.join(ARCHIVE);
        fetch_checked(&format!("{RELEASES}/download/{version}"), ARCHIVE, SUMS, &archive).await?;
        let (file, folder) = (archive.to_string_lossy(), new.to_string_lossy());
        windows_tool("tar", &["-xf", &file, "-C", &folder], Duration::from_secs(120)).await?;
        tokio::fs::remove_file(&archive).await?;
        match ytdlp::version_of(&new.join(tools::exe("yt-dlp"))).await {
            Some(v) if v == *version => tools.adopt(&new, version),
            other => Err(AppError::Internal(format!("yt-dlp {version} startet nicht ({other:?})"))),
        }
    }
    .await;
    let _ = tokio::fs::remove_dir_all(&new).await;
    result
}

/// Every line of `sums` is a checksum and a name, which may be marked with "*".
fn verify(file: &[u8], name: &str, sums: &str) -> Result<(), AppError> {
    let rows = sums.lines().filter_map(|l| l.split_once(char::is_whitespace));
    let expected = rows.map(|(sum, of)| (sum, of.trim().trim_start_matches('*'))).find(|(_, of)| *of == name).map(|(sum, _)| sum.to_ascii_lowercase());
    let actual: String = Sha256::digest(file).iter().map(|b| format!("{b:02x}")).collect();
    if expected.as_deref() == Some(actual.as_str()) { Ok(()) } else { Err(AppError::Internal(format!("{name}: Die Prüfsumme stimmt nicht"))) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_right_checksum_counts() {
        let sum = "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD"; // "abc"
        assert!(verify(b"abc", ARCHIVE, &format!("00  yt-dlp.exe\n{sum}  {ARCHIVE}\n")).is_ok());
        assert!(verify(b"abc", "a.exe", &format!("{sum} *a.exe\n")).is_ok());
        assert!(verify(b"abd", ARCHIVE, &format!("{sum}  {ARCHIVE}")).is_err());
        assert!(verify(b"abc", ARCHIVE, &format!("{sum}  yt-dlp_win_x86.zip")).is_err());
        assert!(verify(b"abc", ARCHIVE, "").is_err());
    }

    #[tokio::test]
    #[ignore = "network"]
    async fn live_update_installs_the_newest_version() {
        let dir = std::env::temp_dir().join(format!("loado-update-{}", std::process::id()));
        let tools = Tools::in_dir(&dir.join("nothing"), dir.join("cache"), dir.join("tools"));
        assert!(tools.yt_dlp_version().is_none());
        let first = update_now(&tools).await.unwrap();
        assert!(first.updated && tools.yt_dlp().is_file(), "{first:?}");
        assert_eq!(ytdlp::version_of(&tools.yt_dlp()).await, tools.yt_dlp_version());
        assert!(!update_now(&tools).await.unwrap().updated);
        // The next start finds it again and removes the older ones.
        std::fs::create_dir_all(dir.join("tools").join("yt-dlp-2020.01.01")).unwrap();
        let again = Tools::in_dir(&dir.join("nothing"), dir.join("cache"), dir.join("tools"));
        assert_eq!(again.yt_dlp_version(), tools.yt_dlp_version());
        assert!(!dir.join("tools").join("yt-dlp-2020.01.01").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
