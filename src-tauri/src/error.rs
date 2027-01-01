//! Error type shared by all commands.
//!
//! The frontend receives `{ code, detail }`. `code` is a stable identifier the
//! UI turns into a user-facing (German) message; `detail` carries technical
//! context for the "Details" view and logs.

use serde::{Deserialize, Serialize, Serializer, ser::SerializeStruct};

#[derive(Debug, Clone, thiserror::Error)]
pub enum AppError {
    #[error("Kein gültiger Link")]
    InvalidUrl,
    #[error("Komponente fehlt: {0}")]
    ToolMissing(String),
    #[error("Zeitüberschreitung")]
    Timeout,
    #[error("Der Link führt zu einer Playlist")]
    Playlist,
    #[error("Livestream läuft noch")]
    LiveStream,
    #[error("Video ist noch nicht veröffentlicht")]
    Upcoming,
    #[error("Datei wurde verschoben oder gelöscht")]
    FileMissing,
    #[error("Download wurde unterbrochen")]
    Interrupted,
    /// LOADO can't be updated right now.
    #[error("Es laufen noch Downloads")]
    DownloadsRunning,
    #[error("KI-Zugriff ist in LOADO ausgeschaltet")]
    AiDisabled,
    #[error("Unbekanntes Format: {0}")]
    UnknownFormat(String),
    #[error("Suchbegriff fehlt oder ist zu lang")]
    InvalidQuery,
    #[error("Dieses KI-Programm ist auf diesem Computer nicht installiert")]
    ClientNotInstalled,
    #[error("Kein Download mit der ID {0}")]
    NotFound(String),
    /// An AI asked for a folder that can't be used at all.
    #[error("Ordner nicht möglich: {0}")]
    FolderInvalid(String),
    /// The user said no to a folder an AI asked for.
    #[error("Ordner nicht erlaubt: {0}")]
    FolderDenied(String),
    /// LOADO is still asking the user about the folder.
    #[error("Ordner wartet auf Erlaubnis: {0}")]
    FolderPending(String),
    #[error("Konfiguration ist nicht lesbar: {0}")]
    ConfigUnreadable(String),
    #[error("{0}")]
    InvalidSection(String),
    /// A failure reported by yt-dlp, classified from its error output.
    #[error("{kind}: {detail}")]
    Extract { kind: ExtractError, detail: String },
    #[error("{0}")]
    Internal(String),
}

/// Classification of yt-dlp error output into cases the UI can explain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtractError {
    Private,
    Unavailable,
    AgeRestricted,
    BotCheck,
    LoginRequired,
    GeoBlocked,
    MembersOnly,
    Network,
    RateLimited,
    UnsupportedUrl,
    FormatUnavailable,
    DiskFull,
    Forbidden,
    /// Copy-protected; can't be downloaded at all.
    Drm,
    Unknown,
}

impl ExtractError {
    pub fn code(self) -> &'static str {
        match self {
            Self::Private => "private",
            Self::Unavailable => "unavailable",
            Self::AgeRestricted => "age_restricted",
            Self::BotCheck => "bot_check",
            Self::LoginRequired => "login_required",
            Self::GeoBlocked => "geo_blocked",
            Self::MembersOnly => "members_only",
            Self::Network => "network",
            Self::RateLimited => "rate_limited",
            Self::UnsupportedUrl => "unsupported_url",
            Self::FormatUnavailable => "format_unavailable",
            Self::DiskFull => "disk_full",
            Self::Forbidden => "forbidden",
            Self::Drm => "drm",
            Self::Unknown => "unknown",
        }
    }

    /// Whether another attempt with fresh links, or with a newer yt-dlp, can
    /// plausibly help. Converting errors only cost time a second time.
    pub fn worth_retry(self, detail: &str) -> bool {
        match self {
            Self::Forbidden | Self::FormatUnavailable | Self::Network => true,
            Self::Unknown => !detail.to_lowercase().contains("postprocessing"),
            _ => false,
        }
    }

    /// Maps yt-dlp's stderr to a known case. Only `ERROR:` lines are
    /// considered so that warnings never change the outcome.
    pub fn classify(stderr: &str) -> Self {
        let errors: String = stderr
            .lines()
            .filter(|l| l.trim_start().starts_with("ERROR:"))
            .collect::<Vec<_>>()
            .join("\n")
            .to_lowercase();
        let text = if errors.is_empty() { stderr.to_lowercase() } else { errors };
        let has = |needles: &[&str]| needles.iter().any(|n| text.contains(n));

        if has(&["drm protected", "drm protection", "is drm", "uses drm", "known to use drm"]) {
            Self::Drm
        } else if has(&["requested format is not available", "requested format not available"]) {
            Self::FormatUnavailable
        } else if has(&["no space left", "errno 28", "not enough space", "disk full"]) {
            Self::DiskFull
        } else if has(&["private video", "video is private", "this account is private"]) {
            Self::Private
        } else if has(&["confirm your age", "age-restricted", "inappropriate for some users"]) {
            Self::AgeRestricted
        } else if has(&["not a bot"]) {
            Self::BotCheck
        } else if has(&["members-only", "join this channel", "available to this channel's members"]) {
            Self::MembersOnly
        } else if has(&["not available in your country", "geo restrict", "geo-restrict", "not made this video available in your country"]) {
            Self::GeoBlocked
        } else if has(&["http error 403", "403: forbidden"]) {
            Self::Forbidden
        } else if has(&["http error 429", "too many requests", "rate-limit", "rate limit"]) {
            Self::RateLimited
        } else if has(&["unsupported url", "no suitable extractor"]) {
            Self::UnsupportedUrl
        } else if has(&["login required", "sign in", "log in", "requires authentication", "only available for registered users", "use --cookies", "login page", "not logged in"]) {
            Self::LoginRequired
        } else if has(&[
            "getaddrinfo",
            "failed to resolve",
            "name or service not known",
            "timed out",
            "connection reset",
            "connection refused",
            "network is unreachable",
            "urlopen error",
            "unable to connect",
            "ssl:",
        ]) {
            Self::Network
        } else if has(&[
            "video unavailable",
            "is unavailable",
            "has been removed",
            "no longer available",
            "is not available",
            "does not exist",
            "unable to find video",
            "no video found",
            "no video could be found",
            "there is no video in this post",
            "no media found",
            "http error 404",
            "video not available",
            "terminated",
        ]) {
            Self::Unavailable
        } else {
            Self::Unknown
        }
    }
}

impl std::fmt::Display for ExtractError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.code())
    }
}

impl AppError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidUrl => "invalid_url",
            Self::ToolMissing(_) => "tool_missing",
            Self::Timeout => "timeout",
            Self::Playlist => "playlist",
            Self::LiveStream => "live",
            Self::Upcoming => "upcoming",
            Self::FileMissing => "file_missing",
            Self::Interrupted => "interrupted",
            Self::AiDisabled => "ai_disabled",
            Self::DownloadsRunning => "downloads_running",
            Self::UnknownFormat(_) => "unknown_format",
            Self::InvalidQuery => "invalid_query",
            Self::ClientNotInstalled => "client_not_installed",
            Self::NotFound(_) => "not_found",
            Self::FolderInvalid(_) => "folder_invalid",
            Self::FolderDenied(_) => "folder_denied",
            Self::FolderPending(_) => "folder_pending",
            Self::ConfigUnreadable(_) => "config_unreadable",
            Self::InvalidSection(_) => "invalid_section",
            Self::Extract { kind, .. } => kind.code(),
            Self::Internal(_) => "internal",
        }
    }

    /// What went wrong, as one German sentence (used where no UI translates
    /// the code). Unlike `message_for` it includes the specifics.
    pub fn message(&self) -> String {
        match self {
            Self::Internal(d) | Self::InvalidSection(d) => d.clone(),
            Self::UnknownFormat(f) => format!("Unbekanntes Format „{f}“."),
            Self::NotFound(id) => format!("Kein Download mit der ID {id}."),
            Self::FolderInvalid(d) => format!("In diesen Ordner kann LOADO nicht speichern: {d}"),
            other => Self::message_for(other.code()).to_string(),
        }
    }

    fn detail(&self) -> Option<String> {
        match self {
            Self::ToolMissing(d)
            | Self::Internal(d)
            | Self::UnknownFormat(d)
            | Self::ConfigUnreadable(d)
            | Self::NotFound(d)
            | Self::FolderInvalid(d)
            | Self::FolderDenied(d)
            | Self::FolderPending(d)
            | Self::InvalidSection(d) => Some(d.clone()),
            Self::Extract { detail, .. } => Some(detail.clone()),
            _ => None,
        }
    }

    /// German explanation for an error code (used where no UI translates it,
    /// e.g. in answers to Claude). Mirrors src/lib/errors.ts.
    pub fn message_for(code: &str) -> &'static str {
        match code {
            "invalid_url" => "Das ist kein gültiger Link.",
            "tool_missing" => "Ein Bestandteil von LOADO fehlt. Bitte LOADO neu installieren.",
            "timeout" => "Die Plattform antwortet nicht.",
            "playlist" => "Der Link führt zu einer Playlist, nicht zu einem einzelnen Video.",
            "live" => "Der Livestream läuft noch; herunterladen geht erst nach dem Ende.",
            "upcoming" => "Das Video ist noch nicht erschienen.",
            "private" => "Das Video ist privat.",
            "unavailable" => "Das Video ist nicht verfügbar (gelöscht oder falscher Link).",
            "age_restricted" => "Das Video ist altersbeschränkt und erfordert eine Anmeldung.",
            "bot_check" => "Die Plattform verlangt eine Bot-Prüfung; später erneut versuchen.",
            "login_required" => "Für dieses Video ist eine Anmeldung nötig.",
            "geo_blocked" => "Das Video ist in diesem Land nicht verfügbar.",
            "members_only" => "Das Video ist nur für Kanalmitglieder.",
            "network" => "Keine Verbindung zur Plattform.",
            "rate_limited" => "Zu viele Anfragen; einige Minuten warten.",
            "unsupported_url" => "Unter diesem Link wurde kein Video gefunden, oder die Seite wird nicht unterstützt.",
            "format_unavailable" => "Diese Qualität ist für das Video nicht verfügbar.",
            "disk_full" => "Nicht genug Speicherplatz.",
            "forbidden" => "Die Plattform hat den Download vorübergehend verweigert; in ein paar Minuten erneut versuchen.",
            "file_missing" => "Die Datei wurde verschoben oder gelöscht.",
            "interrupted" => "Der Download wurde unterbrochen, weil LOADO beendet wurde.",
            "ai_disabled" => "Der KI-Zugriff ist in den LOADO-Einstellungen ausgeschaltet.",
            "unknown_format" => "Unbekanntes Format.",
            "invalid_query" => "Suchbegriff fehlt oder ist zu lang.",
            "invalid_section" => "Der Ausschnitt ist ungültig.",
            "drm" => "Das Video ist kopiergeschützt (DRM) und lässt sich nicht herunterladen.",
            "not_found" => "Diesen Download gibt es nicht (mehr).",
            "folder_invalid" => "In diesen Ordner kann LOADO nicht speichern.",
            "folder_denied" => "Der Nutzer hat diesen Ordner für KIs nicht erlaubt.",
            "folder_pending" => "LOADO fragt den Nutzer gerade, ob dieser Ordner erlaubt ist.",
            _ => "Etwas ist schiefgelaufen.",
        }
    }

    /// Builds an error from a failed yt-dlp run.
    pub fn from_ytdlp(stderr: &str) -> Self {
        let detail = stderr
            .lines()
            .filter(|l| l.trim_start().starts_with("ERROR:"))
            .collect::<Vec<_>>()
            .join("\n");
        let detail = if detail.is_empty() { stderr.trim().to_string() } else { detail };
        Self::Extract { kind: ExtractError::classify(stderr), detail }
    }
}

/// An error as it is shown and saved: what the UI gets from `AppError`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorInfo {
    pub code: String,
    #[serde(default)]
    pub detail: Option<String>,
}

impl From<&AppError> for ErrorInfo {
    fn from(e: &AppError) -> Self {
        Self { code: e.code().to_string(), detail: e.detail() }
    }
}

impl From<std::io::Error> for AppError {
    fn from(e: std::io::Error) -> Self {
        Self::Internal(e.to_string())
    }
}

impl From<serde_json::Error> for AppError {
    fn from(e: serde_json::Error) -> Self {
        Self::Internal(format!("Antwort von yt-dlp nicht lesbar: {e}"))
    }
}

impl From<tauri::Error> for AppError {
    fn from(e: tauri::Error) -> Self {
        Self::Internal(e.to_string())
    }
}

impl Serialize for AppError {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut st = s.serialize_struct("AppError", 2)?;
        st.serialize_field("code", self.code())?;
        st.serialize_field("detail", &self.detail())?;
        st.end()
    }
}

#[cfg(test)]
mod tests {
    use super::ExtractError::*;
    use super::*;

    #[test]
    fn classifies_common_youtube_errors() {
        let cases = [
            ("ERROR: [youtube] abc: Private video. Sign in if you've been granted access", Private),
            ("ERROR: [youtube] abc: Video unavailable", Unavailable),
            ("ERROR: [youtube] aaaaaaaaaaa: This video is unavailable", Unavailable),
            ("ERROR: [TikTok] 123: Unable to find video in feed", Unavailable),
            ("ERROR: [youtube] abc: Sign in to confirm your age. This video may be inappropriate for some users.", AgeRestricted),
            ("ERROR: [youtube] abc: Sign in to confirm you’re not a bot.", BotCheck),
            ("ERROR: [youtube] abc: Join this channel to get access to members-only content", MembersOnly),
            ("ERROR: [youtube] abc: The uploader has not made this video available in your country", GeoBlocked),
            ("ERROR: Unsupported URL: https://www.youtube.com/feed", UnsupportedUrl),
            ("ERROR: No suitable extractor found for URL https://example.org/x", UnsupportedUrl),
            ("ERROR: [Reddit] 6rrwyj: Account authentication is required. Use --cookies-from-browser or --cookies for the authentication.", LoginRequired),
            ("ERROR: [youtube] abc: Unable to download webpage: <urlopen error [Errno 11001] getaddrinfo failed>", Network),
            ("ERROR: [youtube] abc: HTTP Error 429: Too Many Requests", RateLimited),
            ("ERROR: [youtube] abc: Requested format is not available. Use --list-formats", FormatUnavailable),
            ("ERROR: unable to write data: [Errno 28] No space left on device", DiskFull),
            ("ERROR: unable to download video data: HTTP Error 403: Forbidden", Forbidden),
            ("ERROR: [Twitter] 1: No video could be found in this tweet", Unavailable),
            ("ERROR: [Instagram] a: Requested content is not available, rate-limit reached or login required. Use --cookies", RateLimited),
            ("ERROR: [DRM] The requested site is known to use DRM protection. It will NOT be supported.", Drm),
            ("ERROR: something entirely new", Unknown),
        ];
        for (stderr, want) in cases {
            assert_eq!(ExtractError::classify(stderr), want, "{stderr}");
        }
    }

    #[test]
    fn warnings_do_not_affect_classification() {
        let stderr = "WARNING: [youtube] Sign in to confirm your age? no\nERROR: [youtube] abc: Video unavailable";
        assert_eq!(ExtractError::classify(stderr), Unavailable);
    }

    #[test]
    fn serializes_code_and_detail() {
        let err = AppError::from_ytdlp("WARNING: x\nERROR: [youtube] abc: Video unavailable");
        let json = serde_json::to_value(&err).unwrap();
        assert_eq!(json["code"], "unavailable");
        assert_eq!(json["detail"], "ERROR: [youtube] abc: Video unavailable");
        let json = serde_json::to_value(AppError::InvalidUrl).unwrap();
        assert_eq!(json["code"], "invalid_url");
        assert!(json["detail"].is_null());
    }
}
