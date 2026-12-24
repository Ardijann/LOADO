//! Parsing yt-dlp's machine-readable output into overall progress.
//!
//! yt-dlp is started with templates that print one tagged line per event:
//!   LOADO_PLAN <requested formats JSON>|<format_id>|<filesize>
//!   LOADO_DL <status> <downloaded> <total> <total_estimate> <speed> <eta> <format_id>
//!   LOADO_PP <status> <postprocessor>
//!   LOADO_FILE <final path>
//! A video is often downloaded as two parts (video + audio stream); progress
//! is weighted by part size so the bar moves evenly.

use serde::Deserialize;

pub const PLAN_TEMPLATE: &str =
    "before_dl:LOADO_PLAN %(requested_formats.:.{format_id,filesize,filesize_approx})j|%(format_id)s|%(filesize,filesize_approx)s";
pub const DOWNLOAD_TEMPLATE: &str = "download:LOADO_DL %(progress.status)s %(progress.downloaded_bytes)s %(progress.total_bytes)s %(progress.total_bytes_estimate)s %(progress.speed)s %(progress.eta)s %(info.format_id)s";
pub const POSTPROCESS_TEMPLATE: &str = "postprocess:LOADO_PP %(progress.status)s %(progress.postprocessor)s";
pub const FILE_TEMPLATE: &str = "after_move:LOADO_FILE %(filepath)s";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Preparing,
    Downloading,
    Processing,
}

#[derive(Debug, Clone)]
struct Part {
    format_id: String,
    size: Option<f64>,
    downloaded: f64,
    finished: bool,
}

#[derive(Debug, Clone)]
pub struct Tracker {
    parts: Vec<Part>,
    pub stage: Stage,
    pub speed: Option<f64>,
    pub eta: Option<u64>,
    /// Name of the running post-processing step (e.g. "Merger").
    pub step: Option<String>,
    pub final_path: Option<String>,
}

#[derive(Deserialize)]
struct PlanFormat {
    format_id: Option<String>,
    filesize: Option<f64>,
    filesize_approx: Option<f64>,
}

fn num(s: &str) -> Option<f64> {
    s.parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0)
}

impl Default for Tracker {
    fn default() -> Self {
        Self::new()
    }
}

impl Tracker {
    pub fn new() -> Self {
        Self { parts: Vec::new(), stage: Stage::Preparing, speed: None, eta: None, step: None, final_path: None }
    }

    /// Consumes one output line. Returns true if it was a progress line.
    pub fn feed(&mut self, line: &str) -> bool {
        let line = line.trim_end_matches(['\r', '\n']);
        if let Some(rest) = line.strip_prefix("LOADO_PLAN ") {
            self.plan(rest);
        } else if let Some(rest) = line.strip_prefix("LOADO_DL ") {
            self.download(rest);
        } else if let Some(rest) = line.strip_prefix("LOADO_PP ") {
            let mut it = rest.split_whitespace();
            let status = it.next().unwrap_or_default();
            let name = it.next().unwrap_or_default();
            // Thumbnail conversion can run before the download; only steps
            // after the last part count as processing.
            if status == "started" && self.all_parts_finished() {
                self.stage = Stage::Processing;
                self.step = Some(name.to_string());
                self.speed = None;
                self.eta = None;
            }
        } else if let Some(rest) = line.strip_prefix("LOADO_FILE ") {
            self.final_path = Some(rest.trim().to_string());
        } else {
            return false;
        }
        true
    }

    fn plan(&mut self, rest: &str) {
        let mut fields = rest.splitn(3, '|');
        let requested = fields.next().unwrap_or("NA");
        let format_id = fields.next().unwrap_or("NA");
        let size = fields.next().and_then(num);

        let parts: Vec<Part> = serde_json::from_str::<Vec<PlanFormat>>(requested)
            .unwrap_or_default()
            .into_iter()
            .map(|f| Part {
                format_id: f.format_id.unwrap_or_default(),
                size: f.filesize.or(f.filesize_approx),
                downloaded: 0.0,
                finished: false,
            })
            .collect();
        self.parts = if parts.is_empty() {
            vec![Part { format_id: format_id.to_string(), size, downloaded: 0.0, finished: false }]
        } else {
            parts
        };
    }

    fn download(&mut self, rest: &str) {
        let f: Vec<&str> = rest.split_whitespace().collect();
        if f.len() < 7 {
            return;
        }
        let (status, downloaded, total, estimate, speed, eta, format_id) =
            (f[0], num(f[1]), num(f[2]), num(f[3]), num(f[4]), num(f[5]), f[6]);

        self.stage = Stage::Downloading;
        self.speed = speed;
        self.eta = eta.map(|e| e as u64);

        let idx = match self.parts.iter().position(|p| p.format_id == format_id) {
            Some(i) => i,
            None => {
                self.parts.push(Part { format_id: format_id.to_string(), size: None, downloaded: 0.0, finished: false });
                self.parts.len() - 1
            }
        };
        let part = &mut self.parts[idx];
        if let Some(t) = total.or(estimate) {
            part.size = Some(t);
        }
        if let Some(d) = downloaded {
            part.downloaded = d;
        }
        if status == "finished" {
            part.finished = true;
            if let Some(s) = part.size {
                part.downloaded = s;
            }
        }
    }

    fn all_parts_finished(&self) -> bool {
        !self.parts.is_empty() && self.parts.iter().all(|p| p.finished)
    }

    /// Overall download progress 0..1, or None while unknown.
    pub fn fraction(&self) -> Option<f64> {
        if self.parts.is_empty() {
            return None;
        }
        let all_sized = self.parts.iter().all(|p| p.size.is_some_and(|s| s > 0.0));
        let f = if all_sized {
            let total: f64 = self.parts.iter().filter_map(|p| p.size).sum();
            let done: f64 = self.parts.iter().map(|p| p.downloaded.min(p.size.unwrap_or(0.0))).sum();
            done / total
        } else {
            let per: f64 = self
                .parts
                .iter()
                .map(|p| match (p.finished, p.size) {
                    (true, _) => 1.0,
                    (false, Some(s)) if s > 0.0 => (p.downloaded / s).min(1.0),
                    _ => 0.0,
                })
                .sum();
            per / self.parts.len() as f64
        };
        Some(f.clamp(0.0, 1.0))
    }

    pub fn downloaded_bytes(&self) -> u64 {
        self.parts.iter().map(|p| p.downloaded).sum::<f64>() as u64
    }

    pub fn total_bytes(&self) -> Option<u64> {
        self.parts.iter().map(|p| p.size).sum::<Option<f64>>().map(|t| t as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weights_parts_by_size() {
        let mut t = Tracker::new();
        assert!(t.feed(
            r#"LOADO_PLAN [{"format_id": "401", "filesize": 900, "filesize_approx": 901}, {"format_id": "251", "filesize": 100, "filesize_approx": null}]|401+251|1000"#
        ));
        assert_eq!(t.stage, Stage::Preparing);
        assert_eq!(t.fraction(), Some(0.0));

        t.feed("LOADO_DL downloading 450 900 NA 1000.5 12 401");
        assert_eq!(t.stage, Stage::Downloading);
        assert_eq!(t.fraction(), Some(0.45));
        assert_eq!(t.eta, Some(12));
        assert_eq!(t.speed, Some(1000.5));

        t.feed("LOADO_DL finished 900 900 NA NA NA 401");
        t.feed("LOADO_DL downloading 50 100 NA 10 1 251");
        assert_eq!(t.fraction(), Some(0.95));
        assert_eq!(t.total_bytes(), Some(1000));
        assert_eq!(t.downloaded_bytes(), 950);
    }

    #[test]
    fn single_combined_format_and_processing() {
        let mut t = Tracker::new();
        t.feed("LOADO_PLAN NA|h264_540p_2240963-1|2953029");
        // Thumbnail conversion before download is not "processing".
        t.feed("LOADO_PP started ThumbnailsConvertor");
        assert_eq!(t.stage, Stage::Preparing);
        t.feed("LOADO_DL downloading 1000000 NA 2953029 NA NA h264_540p_2240963-1");
        assert!((t.fraction().unwrap() - 0.3386).abs() < 0.001);
        t.feed("LOADO_DL finished 2953029 2953029 NA NA NA h264_540p_2240963-1");
        t.feed("LOADO_PP started ExtractAudio");
        assert_eq!(t.stage, Stage::Processing);
        assert_eq!(t.step.as_deref(), Some("ExtractAudio"));
        assert_eq!(t.fraction(), Some(1.0));
        t.feed(r"LOADO_FILE C:\Users\me\Downloads\tmp\Ä Titel mit Leerzeichen.mp3");
        assert_eq!(t.final_path.as_deref(), Some(r"C:\Users\me\Downloads\tmp\Ä Titel mit Leerzeichen.mp3"));
    }

    #[test]
    fn unknown_sizes_fall_back_to_equal_weights() {
        let mut t = Tracker::new();
        t.feed(r#"LOADO_PLAN [{"format_id": "a", "filesize": null, "filesize_approx": null}, {"format_id": "b", "filesize": null, "filesize_approx": null}]|a+b|NA"#);
        t.feed("LOADO_DL downloading 5 NA NA NA NA a");
        assert_eq!(t.fraction(), Some(0.0));
        t.feed("LOADO_DL finished 10 NA NA NA NA a");
        assert_eq!(t.fraction(), Some(0.5));
    }

    #[test]
    fn ignores_other_lines() {
        let mut t = Tracker::new();
        assert!(!t.feed("[youtube] Extracting URL: https://..."));
        assert!(!t.feed("WARNING: something"));
        assert!(t.fraction().is_none());
        // Malformed progress line must not panic.
        assert!(t.feed("LOADO_DL downloading"));
    }
}
