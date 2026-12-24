//! Download presets and the yt-dlp arguments they map to.
//!
//! The UI offers a handful of understandable choices; the codec and container
//! details live here.

use serde::{Deserialize, Serialize};

use crate::platform::Platform;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Preset {
    /// Highest quality that plays on a standard Windows install.
    Best,
    /// H.264 + AAC in MP4: plays everywhere, imports into any editor.
    Compatible,
    /// A specific quality (shorter frame side, e.g. 720).
    Quality { quality: u32 },
    Mp3,
    /// Original AAC audio track without re-encoding.
    M4a,
}

/// HEVC needs a paid codec extension on Windows, so it is only used when a
/// video has nothing else (TikTok serves its top quality as HEVC only).
pub const NO_HEVC: &str = "[vcodec!~='^(hev|hvc|h265|bytevc)']";

impl Preset {
    pub fn is_audio(self) -> bool {
        matches!(self, Preset::Mp3 | Preset::M4a)
    }

    /// Parses a format name as Claude passes it ("best", "720p", "mp3", …).
    pub fn from_name(name: &str) -> Option<Preset> {
        let n = name.trim().to_ascii_lowercase();
        match n.as_str() {
            "" | "best" | "beste" | "video" => Some(Preset::Best),
            "compatible" | "kompatibel" | "mp4" | "h264" => Some(Preset::Compatible),
            "mp3" | "audio" => Some(Preset::Mp3),
            "m4a" | "aac" => Some(Preset::M4a),
            "8k" => Some(Preset::Quality { quality: 4320 }),
            "4k" | "uhd" => Some(Preset::Quality { quality: 2160 }),
            "2k" => Some(Preset::Quality { quality: 1440 }),
            "full hd" | "fullhd" | "fhd" => Some(Preset::Quality { quality: 1080 }),
            "hd" => Some(Preset::Quality { quality: 720 }),
            other => other
                .trim_end_matches('p')
                .parse::<u32>()
                .ok()
                .filter(|q| (144..=4320).contains(q))
                .map(|quality| Preset::Quality { quality }),
        }
    }

    /// Short German label, e.g. for answers to Claude.
    pub fn label(self) -> String {
        match self {
            Preset::Best => "Beste Qualität".into(),
            Preset::Compatible => "MP4 kompatibel".into(),
            Preset::Quality { quality: q } if q >= 4320 => "8K".into(),
            Preset::Quality { quality: q } if q >= 2160 => "4K".into(),
            Preset::Quality { quality } => format!("{quality}p"),
            Preset::Mp3 => "MP3".into(),
            Preset::M4a => "M4A".into(),
        }
    }

    /// Format selection and post-processing arguments for yt-dlp. `clip`:
    /// only a section is downloaded and re-encoded to H.264 (see `clip`),
    /// so MP4 sources are used and HEVC is fine there.
    pub fn args(self, platform: Platform, clip: bool) -> Vec<String> {
        // TikTok formats already contain audio, and its separate "audio"
        // format is the background music track, not the video's sound.
        // Audio-only sites (SoundCloud) match "b" with their sound tracks.
        let combined_only = platform == Platform::TikTok;

        let video_format = match (combined_only, clip) {
            (true, false) => format!("b{NO_HEVC}/b"),
            (false, false) => format!("bv*{NO_HEVC}+ba/b{NO_HEVC}/bv*+ba/b"),
            (true, true) => "b[ext=mp4]/b".to_string(),
            (false, true) => "bv*[ext=mp4]+ba[ext=m4a]/b[ext=mp4]/bv*+ba/b".to_string(),
        };

        let mut a: Vec<String> = Vec::new();
        let mut push = |items: &[&str]| a.extend(items.iter().map(|s| s.to_string()));

        match self {
            Preset::Best => {
                push(&["-f", &video_format, "--merge-output-format", "mp4/mkv"]);
            }
            Preset::Compatible => {
                push(&["-f", &video_format, "-S", "vcodec:h264,res,acodec:aac", "--merge-output-format", "mp4"]);
            }
            Preset::Quality { quality } => {
                let sort = format!("res:{quality},vcodec:h264,acodec:aac");
                push(&["-f", &video_format, "-S", &sort, "--merge-output-format", "mp4/mkv"]);
            }
            Preset::Mp3 => {
                // Clips prefer AAC (M4A): it can be cut cleanly.
                let f = match (combined_only, clip) {
                    (true, _) => "b",
                    (false, false) => "ba[audio_channels<=2]/ba/b",
                    (false, true) => "ba[ext=m4a][audio_channels<=2]/ba[ext=m4a]/ba/b",
                };
                push(&["-f", f, "-x", "--audio-format", "mp3", "--audio-quality", "0"]);
                // LAME only encodes stereo; downmix 5.1 sources.
                push(&["--postprocessor-args", "ExtractAudio:-ac 2"]);
            }
            Preset::M4a => {
                let f = if combined_only { "b" } else { "ba[ext=m4a][audio_channels<=2]/ba[ext=m4a]/ba/b" };
                push(&["-f", f, "-x", "--audio-format", "m4a"]);
            }
        }

        if !self.is_audio() && !clip {
            // MP4/MKV only; WebM can't carry a cover image.
            push(&["--remux-video", "webm>mkv", "--embed-chapters"]);
        }
        push(&["--embed-metadata", "--embed-thumbnail", "--convert-thumbnails", "jpg"]);
        a
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn joined(p: Preset, platform: Platform) -> String {
        p.args(platform, false).join(" ")
    }

    #[test]
    fn clips_use_mp4_sources_without_chapters() {
        let clip = Preset::Best.args(Platform::YouTube, true).join(" ");
        assert!(clip.contains("bv*[ext=mp4]+ba[ext=m4a]"), "{clip}");
        assert!(!clip.contains("--embed-chapters") && !clip.contains("--remux-video"));
        let tiktok = Preset::Best.args(Platform::TikTok, true).join(" ");
        assert!(tiktok.contains("-f b[ext=mp4]/b"), "{tiktok}");
        // Audio clips prefer AAC, which cuts cleanly.
        let mp3 = Preset::Mp3.args(Platform::YouTube, true).join(" ");
        assert!(mp3.contains("-f ba[ext=m4a][audio_channels<=2]"), "{mp3}");
        assert_eq!(Preset::M4a.args(Platform::YouTube, true), Preset::M4a.args(Platform::YouTube, false));
    }

    #[test]
    fn video_presets_avoid_hevc_and_pick_containers() {
        let best = joined(Preset::Best, Platform::YouTube);
        assert!(best.contains(&format!("bv*{NO_HEVC}+ba")));
        assert!(best.contains("--merge-output-format mp4/mkv"));
        assert!(best.contains("--embed-thumbnail"));

        let compat = joined(Preset::Compatible, Platform::YouTube);
        assert!(compat.contains("-S vcodec:h264,res,acodec:aac"));
        assert!(compat.contains("--merge-output-format mp4"));

        let q = joined(Preset::Quality { quality: 720 }, Platform::YouTube);
        assert!(q.contains("-S res:720,"));
    }

    #[test]
    fn tiktok_never_merges_the_music_track() {
        for p in [Preset::Best, Preset::Compatible, Preset::Mp3, Preset::M4a] {
            let args = p.args(Platform::TikTok, false);
            let f = &args[args.iter().position(|a| a == "-f").unwrap() + 1];
            assert!(!f.contains("ba"), "{p:?}: {f}");
        }
    }

    #[test]
    fn audio_presets_extract_audio() {
        let mp3 = joined(Preset::Mp3, Platform::YouTube);
        assert!(mp3.contains("-x --audio-format mp3 --audio-quality 0"));
        assert!(mp3.contains("ExtractAudio:-ac 2"));
        assert!(!mp3.contains("--embed-chapters"));
        let m4a = joined(Preset::M4a, Platform::YouTube);
        assert!(m4a.contains("ba[ext=m4a]"));
        assert!(!m4a.contains("-ac 2"), "stream copy can't be combined with filters");
    }

    #[test]
    fn parses_format_names() {
        assert_eq!(Preset::from_name("best"), Some(Preset::Best));
        assert_eq!(Preset::from_name(""), Some(Preset::Best));
        assert_eq!(Preset::from_name("Compatible"), Some(Preset::Compatible));
        assert_eq!(Preset::from_name("720p"), Some(Preset::Quality { quality: 720 }));
        assert_eq!(Preset::from_name("1080"), Some(Preset::Quality { quality: 1080 }));
        assert_eq!(Preset::from_name("4K"), Some(Preset::Quality { quality: 2160 }));
        assert_eq!(Preset::from_name("MP3"), Some(Preset::Mp3));
        assert_eq!(Preset::from_name("m4a"), Some(Preset::M4a));
        assert_eq!(Preset::from_name("99999p"), None);
        assert_eq!(Preset::from_name("gif"), None);
        assert_eq!(Preset::Quality { quality: 2160 }.label(), "4K");
    }

    #[test]
    fn deserializes_from_ui_shape() {
        let p: Preset = serde_json::from_str(r#"{"kind":"quality","quality":1080}"#).unwrap();
        assert_eq!(p, Preset::Quality { quality: 1080 });
        let p: Preset = serde_json::from_str(r#"{"kind":"mp3"}"#).unwrap();
        assert_eq!(p, Preset::Mp3);
    }
}
