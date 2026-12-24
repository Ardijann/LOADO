//! Downloading only part of a video ("Ausschnitt").
//!
//! yt-dlp fetches just the requested time range. Video clips are re-encoded
//! so the cut is exact to the frame (without re-encoding a cut can only
//! happen at keyframes, often a second or two off). The result is always an
//! H.264 MP4 that plays everywhere. The encoder is the best one this PC
//! offers: the graphics card if possible, else Windows' own encoder, else a
//! software encoder.

use std::process::Stdio;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::process::Command;
use tokio::sync::OnceCell;

use crate::error::AppError;
use crate::process::ProcessTree;
use crate::tools::{Tools, exe};

/// A time range in seconds; without an end it goes to the end of the video.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Section {
    pub start: f64,
    #[serde(default)]
    pub end: Option<f64>,
}

/// "90", "1:30", "01:02:03", "1:30.5" → seconds.
pub fn parse_time(text: &str) -> Option<f64> {
    let t = text.trim().trim_end_matches('s');
    if t.is_empty() {
        return None;
    }
    let parts: Vec<&str> = t.split(':').collect();
    if parts.len() > 3 {
        return None;
    }
    let mut total = 0.0;
    for (i, part) in parts.iter().enumerate() {
        let value: f64 = part.trim().parse().ok().filter(|v: &f64| v.is_finite() && *v >= 0.0)?;
        // Minutes and seconds after the first field must stay below 60.
        if i > 0 && value >= 60.0 {
            return None;
        }
        total = total * 60.0 + value;
    }
    Some(total)
}

/// 80.0 → "1:20", 3723.0 → "1:02:03"
pub fn clock(seconds: f64) -> String {
    let s = seconds.round() as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

impl Section {
    /// Builds a section from start and end as typed. Neither means "the whole
    /// video" (`None`).
    pub fn from_input(start: Option<&str>, end: Option<&str>) -> Result<Option<Section>, AppError> {
        let parse = |label: &str, v: Option<&str>| -> Result<Option<f64>, AppError> {
            match v.map(str::trim).filter(|s| !s.is_empty()) {
                None => Ok(None),
                Some(s) => parse_time(s).map(Some).ok_or_else(|| AppError::InvalidSection(format!("{label} „{s}“ ist keine Zeitangabe (z. B. 1:20 oder 1:02:03)."))),
            }
        };
        let (start, end) = (parse("Start", start)?, parse("Ende", end)?);
        if start.is_none() && end.is_none() {
            return Ok(None);
        }
        Section { start: start.unwrap_or(0.0), end }.check().map(Some)
    }

    fn check(self) -> Result<Section, AppError> {
        match self.end {
            Some(end) if end - self.start < 0.5 => {
                Err(AppError::InvalidSection(format!("Der Ausschnitt ist zu kurz ({}–{}).", clock(self.start), clock(end))))
            }
            _ => Ok(self),
        }
    }

    /// Limits the section to the video's length, if that is known.
    pub fn fit(self, duration: Option<f64>) -> Result<Section, AppError> {
        let Some(d) = duration else { return Ok(self) };
        if self.start >= d {
            return Err(AppError::InvalidSection(format!("Der Start ({}) liegt hinter dem Videoende ({}).", clock(self.start), clock(d))));
        }
        Section { end: Some(self.end.map_or(d, |e| e.min(d))), ..self }.check()
    }

    /// "1:20–2:05"
    pub fn label(&self) -> String {
        match self.end {
            Some(end) => format!("{}–{}", clock(self.start), clock(end)),
            None => format!("ab {}", clock(self.start)),
        }
    }

    /// For file names (no colons on Windows): "1m20s-2m05s"
    fn file_label(&self) -> String {
        let part = |t: f64| {
            let s = t.round() as u64;
            if s >= 3600 { format!("{}h{:02}m{:02}s", s / 3600, s / 60 % 60, s % 60) } else { format!("{}m{:02}s", s / 60, s % 60) }
        };
        format!("{}-{}", part(self.start), self.end.map_or("Ende".into(), part))
    }

    /// Adds " (Ausschnitt …)" before the extension of an output template.
    pub fn name_template(&self, template: &str) -> String {
        template.replacen(".%(ext)s", &format!(" (Ausschnitt {}).%(ext)s", self.file_label()), 1)
    }

    /// yt-dlp arguments for this section. The cut is re-encoded so it is
    /// exact: video with `encoder` (without one it falls back to the
    /// nearest keyframe), audio always (cheap, and some audio containers
    /// can't be cut precisely otherwise).
    pub fn args(&self, encoder: Option<&Encoder>, video: bool) -> Vec<String> {
        let mut a = vec!["--download-sections".to_string(), format!("*{:.3}-{}", self.start, self.end.map_or("inf".into(), |e| format!("{e:.3}")))];
        let output = match (video, encoder) {
            (true, Some(enc)) => Some(format!("ffmpeg_o:{} -c:a aac -b:a 192k", enc.args.join(" "))),
            (true, None) => None,
            (false, _) => Some("ffmpeg_o:-vn -c:a aac -b:a 192k".to_string()),
        };
        if let Some(output) = output {
            a.push("--force-keyframes-at-cuts".into());
            a.push("--downloader-args".into());
            a.push(output);
        }
        a
    }
}

/// An H.264 encoder and the settings that give it good quality.
#[derive(Debug, Clone, PartialEq)]
pub struct Encoder {
    pub name: &'static str,
    pub args: &'static [&'static str],
}

/// Best first: graphics cards (NVIDIA, Intel, AMD), Windows' Media
/// Foundation encoder (uses the hardware if it can), then OpenH264.
const CANDIDATES: [Encoder; 5] = [
    Encoder { name: "h264_nvenc", args: &["-c:v", "h264_nvenc", "-preset", "p5", "-rc", "vbr", "-cq", "21", "-b:v", "0", "-pix_fmt", "yuv420p"] },
    Encoder { name: "h264_qsv", args: &["-c:v", "h264_qsv", "-global_quality", "22", "-pix_fmt", "nv12"] },
    Encoder { name: "h264_amf", args: &["-c:v", "h264_amf", "-quality", "quality", "-rc", "cqp", "-qp_i", "20", "-qp_p", "22", "-pix_fmt", "yuv420p"] },
    Encoder { name: "h264_mf", args: &["-c:v", "h264_mf", "-rate_control", "quality", "-quality", "85", "-pix_fmt", "nv12"] },
    Encoder { name: "libopenh264", args: &["-c:v", "libopenh264", "-b:v", "16M", "-pix_fmt", "yuv420p"] },
];

static ENCODER: OnceCell<Option<Encoder>> = OnceCell::const_new();

/// The best working encoder on this PC (tested once, then remembered).
pub async fn encoder(tools: &Tools) -> Option<Encoder> {
    ENCODER
        .get_or_init(|| async {
            for candidate in CANDIDATES {
                if works(tools, &candidate).await {
                    return Some(candidate);
                }
            }
            None
        })
        .await
        .clone()
}

/// Encodes a fraction of a second of a test picture with the encoder.
async fn works(tools: &Tools, enc: &Encoder) -> bool {
    let mut cmd = Command::new(tools.ffmpeg_dir.join(exe("ffmpeg")));
    cmd.args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "color=c=black:s=1280x720:r=30", "-t", "0.2"])
        .args(enc.args)
        .args(["-f", "null", "-"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let Ok(child) = cmd.spawn() else { return false };
    let Ok(_tree) = ProcessTree::attach(&child) else { return false };
    matches!(tokio::time::timeout(Duration::from_secs(20), child.wait_with_output()).await, Ok(Ok(out)) if out.status.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_times() {
        assert_eq!(parse_time("90"), Some(90.0));
        assert_eq!(parse_time("1:30"), Some(90.0));
        assert_eq!(parse_time("01:02:03"), Some(3723.0));
        assert_eq!(parse_time("1:30.5"), Some(90.5));
        assert_eq!(parse_time("75s"), Some(75.0));
        assert_eq!(parse_time("1:75"), None);
        assert_eq!(parse_time("1:2:3:4"), None);
        assert_eq!(parse_time("abc"), None);
        assert_eq!(parse_time("-5"), None);
    }

    #[test]
    fn reads_sections_and_fits_them_to_the_video() {
        let fit = |start: Option<&str>, end: Option<&str>, duration: Option<f64>| Section::from_input(start, end).and_then(|s| s.unwrap().fit(duration));
        assert_eq!(Section::from_input(None, Some(" ")).unwrap(), None);
        assert_eq!(fit(Some("1:00"), Some("1:10"), Some(635.0)).unwrap(), Section { start: 60.0, end: Some(70.0) });
        // Only a start: until the end. Only an end: from the beginning.
        assert_eq!(fit(Some("10:00"), None, Some(635.0)).unwrap(), Section { start: 600.0, end: Some(635.0) });
        assert_eq!(fit(None, Some("0:30"), Some(635.0)).unwrap(), Section { start: 0.0, end: Some(30.0) });
        // End past the video is clamped; an unknown length leaves it open.
        assert_eq!(fit(Some("10:00"), Some("99:00"), Some(635.0)).unwrap(), Section { start: 600.0, end: Some(635.0) });
        assert_eq!(fit(Some("1:00"), None, None).unwrap(), Section { start: 60.0, end: None });
        assert!(matches!(fit(Some("20:00"), None, Some(635.0)), Err(AppError::InvalidSection(_))));
        assert!(matches!(Section::from_input(Some("1:10"), Some("1:00")), Err(AppError::InvalidSection(_))));
        assert!(matches!(Section::from_input(Some("eins"), None), Err(AppError::InvalidSection(_))));
    }

    #[test]
    fn labels_and_args() {
        let s = Section { start: 80.0, end: Some(125.0) };
        let open = Section { start: 80.0, end: None };
        assert_eq!((open.label().as_str(), open.file_label().as_str()), ("ab 1:20", "1m20s-Ende"));
        assert_eq!(open.args(None, true)[1], "*80.000-inf");
        assert_eq!(s.label(), "1:20–2:05");
        assert_eq!(s.name_template("%(title).150B.%(ext)s"), "%(title).150B (Ausschnitt 1m20s-2m05s).%(ext)s");
        assert_eq!(Section { start: 3600.0, end: Some(3723.0) }.file_label(), "1h00m00s-1h02m03s");

        let enc = &CANDIDATES[0];
        let video = s.args(Some(enc), true).join(" ");
        assert!(video.starts_with("--download-sections *80.000-125.000 --force-keyframes-at-cuts --downloader-args ffmpeg_o:-c:v h264_nvenc"), "{video}");
        assert!(video.ends_with("-c:a aac -b:a 192k"));
        let audio = s.args(None, false).join(" ");
        assert_eq!(audio, "--download-sections *80.000-125.000 --force-keyframes-at-cuts --downloader-args ffmpeg_o:-vn -c:a aac -b:a 192k");
        assert_eq!(s.args(None, true).join(" "), "--download-sections *80.000-125.000");
    }

    /// `cargo test -- --ignored live_encoder`
    #[tokio::test]
    #[ignore]
    async fn live_encoder_detected() {
        let tools = Tools::for_tests();
        let enc = encoder(&tools).await;
        println!("encoder: {:?}", enc.as_ref().map(|e| e.name));
        assert!(enc.is_some());
    }
}
