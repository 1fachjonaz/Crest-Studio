//! Video, recording and streaming settings with validation.
//!
//! Stream keys are *not* stored here: a profile only carries the name of a
//! credential that lives in the OS credential store (see `crest-platform`).

use crate::error::{CoreError, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Resolution {
    pub width: u32,
    pub height: u32,
}

impl Resolution {
    pub const fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }
}

/// Frame rate as a fraction, so 59.94 (60000/1001) is exact.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameRate {
    pub num: u32,
    pub den: u32,
}

impl FrameRate {
    pub const fn fps(n: u32) -> Self {
        Self { num: n, den: 1 }
    }
    pub fn as_f64(self) -> f64 {
        self.num as f64 / self.den as f64
    }
    /// Frame interval in nanoseconds.
    pub fn interval_ns(self) -> u64 {
        (self.den as u64 * 1_000_000_000) / self.num as u64
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScaleFilter {
    Bilinear,
    Bicubic,
    Lanczos,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VideoSettings {
    /// Canvas size the scene is composed at.
    pub base: Resolution,
    /// Size sent to the encoders.
    pub output: Resolution,
    pub fps: FrameRate,
    pub scale_filter: ScaleFilter,
}

impl Default for VideoSettings {
    fn default() -> Self {
        Self {
            base: Resolution::new(1920, 1080),
            output: Resolution::new(1920, 1080),
            fps: FrameRate::fps(60),
            scale_filter: ScaleFilter::Bicubic,
        }
    }
}

const MAX_DIM: u32 = 7680;

fn check_res(r: Resolution, what: &str) -> Result<()> {
    if r.width < 32 || r.height < 32 || r.width > MAX_DIM || r.height > MAX_DIM {
        return Err(CoreError::Invalid(format!(
            "{what} resolution {}x{} must be between 32 and {MAX_DIM}",
            r.width, r.height
        )));
    }
    // NV12 / 4:2:0 needs even dimensions.
    if r.width % 2 != 0 || r.height % 2 != 0 {
        return Err(CoreError::Invalid(format!(
            "{what} resolution {}x{} must have even width and height",
            r.width, r.height
        )));
    }
    Ok(())
}

impl VideoSettings {
    pub fn validate(&self) -> Result<()> {
        check_res(self.base, "base")?;
        check_res(self.output, "output")?;
        if self.output.width > self.base.width || self.output.height > self.base.height {
            return Err(CoreError::Invalid(
                "output resolution must not exceed base resolution".into(),
            ));
        }
        if self.fps.den == 0 || self.fps.num == 0 {
            return Err(CoreError::Invalid("frame rate must be positive".into()));
        }
        let f = self.fps.as_f64();
        if !(1.0..=240.0).contains(&f) {
            return Err(CoreError::Invalid(format!(
                "frame rate {f:.3} must be between 1 and 240"
            )));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Codec {
    H264,
    Hevc,
    Av1,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EncoderBackend {
    /// Pick the best available hardware encoder, else x264.
    Auto,
    Nvenc,
    Amf,
    QuickSync,
    Software,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum RateControl {
    /// Constant bitrate — required by most streaming platforms.
    Cbr { kbps: u32 },
    /// Variable bitrate with a cap.
    Vbr { kbps: u32, max_kbps: u32 },
    /// Constant quality (CQP/CRF/CQ depending on encoder). Lower = better.
    Quality { level: u8 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EncoderSettings {
    pub backend: EncoderBackend,
    pub codec: Codec,
    pub rate: RateControl,
    /// Keyframe interval in seconds. 2 is what Twitch/YouTube expect.
    pub keyframe_sec: u8,
    /// Speed/quality preset, 1 (fastest) – 7 (best quality).
    pub preset: u8,
}

impl EncoderSettings {
    pub fn validate(&self) -> Result<()> {
        match self.rate {
            RateControl::Cbr { kbps } if !(200..=150_000).contains(&kbps) => {
                return Err(CoreError::Invalid(
                    "bitrate must be between 200 and 150000 kbps".into(),
                ))
            }
            RateControl::Vbr { kbps, max_kbps } if kbps < 200 || max_kbps < kbps => {
                return Err(CoreError::Invalid(
                    "VBR needs bitrate ≥ 200 and max ≥ bitrate".into(),
                ))
            }
            RateControl::Quality { level } if level > 51 => {
                return Err(CoreError::Invalid("quality level must be 0–51".into()))
            }
            _ => {}
        }
        if !(1..=10).contains(&self.keyframe_sec) {
            return Err(CoreError::Invalid(
                "keyframe interval must be 1–10 s".into(),
            ));
        }
        if !(1..=7).contains(&self.preset) {
            return Err(CoreError::Invalid("preset must be 1–7".into()));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Container {
    /// Survives crashes; default.
    Mkv,
    /// Fragmented MP4: also survives crashes, plays everywhere.
    FragmentedMp4,
    Mp4,
    Mov,
}

impl Container {
    pub fn extension(self) -> &'static str {
        match self {
            Container::Mkv => "mkv",
            Container::FragmentedMp4 | Container::Mp4 => "mp4",
            Container::Mov => "mov",
        }
    }
    pub fn crash_safe(self) -> bool {
        matches!(self, Container::Mkv | Container::FragmentedMp4)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordingProfile {
    pub name: String,
    pub folder: PathBuf,
    /// File name pattern; `{date}` `{time}` `{scene}` are replaced.
    pub file_pattern: String,
    /// Put recordings into `folder/YYYY-MM/`.
    pub monthly_subfolders: bool,
    pub container: Container,
    /// Losslessly remux MKV → MP4 after stopping.
    pub remux_to_mp4: bool,
    pub encoder: EncoderSettings,
    /// Bit mask of audio tracks written to the file (bit 0 = track 1).
    pub audio_tracks: u8,
    pub audio_kbps: u32,
}

impl RecordingProfile {
    pub fn validate(&self) -> Result<()> {
        if self.name.trim().is_empty() {
            return Err(CoreError::EmptyName);
        }
        if self.audio_tracks == 0 || self.audio_tracks & 0b1100_0000 != 0 {
            return Err(CoreError::Invalid("select 1–6 audio tracks".into()));
        }
        if !self.file_pattern.contains("{date}") && !self.file_pattern.contains("{time}") {
            return Err(CoreError::Invalid(
                "file name pattern needs {date} or {time} so recordings don't overwrite each other"
                    .into(),
            ));
        }
        if self
            .file_pattern
            .contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        {
            return Err(CoreError::Invalid(
                "file name pattern contains characters Windows forbids".into(),
            ));
        }
        self.encoder.validate()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StreamProtocol {
    Rtmp,
    Rtmps,
    Srt,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StreamProfile {
    pub name: String,
    /// e.g. "Twitch", "YouTube", "Custom" — only for display and presets.
    pub service: String,
    pub server_url: String,
    /// Name of the entry in the OS credential store that holds the key.
    pub credential: String,
    pub encoder: EncoderSettings,
    pub audio_kbps: u32,
    pub auto_reconnect: bool,
    pub reconnect_max_attempts: u32,
}

impl StreamProfile {
    pub fn protocol(&self) -> Result<StreamProtocol> {
        let u = self.server_url.trim().to_ascii_lowercase();
        if u.starts_with("rtmps://") {
            Ok(StreamProtocol::Rtmps)
        } else if u.starts_with("rtmp://") {
            Ok(StreamProtocol::Rtmp)
        } else if u.starts_with("srt://") {
            Ok(StreamProtocol::Srt)
        } else {
            Err(CoreError::Invalid(
                "server URL must start with rtmp://, rtmps:// or srt://".into(),
            ))
        }
    }

    pub fn validate(&self) -> Result<()> {
        if self.name.trim().is_empty() || self.credential.trim().is_empty() {
            return Err(CoreError::EmptyName);
        }
        self.protocol()?;
        if !matches!(self.encoder.rate, RateControl::Cbr { .. }) {
            return Err(CoreError::Invalid(
                "streaming needs constant bitrate (CBR)".into(),
            ));
        }
        self.encoder.validate()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enc() -> EncoderSettings {
        EncoderSettings {
            backend: EncoderBackend::Auto,
            codec: Codec::H264,
            rate: RateControl::Cbr { kbps: 6000 },
            keyframe_sec: 2,
            preset: 4,
        }
    }

    #[test]
    fn video_defaults_valid_and_odd_rejected() {
        VideoSettings::default().validate().unwrap();
        let mut v = VideoSettings {
            output: Resolution::new(1279, 720),
            ..Default::default()
        };
        assert!(v.validate().is_err());
        v.output = Resolution::new(2560, 1440);
        assert!(v.validate().is_err(), "output bigger than base");
    }

    #[test]
    fn ntsc_rate() {
        let f = FrameRate {
            num: 60000,
            den: 1001,
        };
        assert_eq!(f.interval_ns(), 16_683_333);
        let v = VideoSettings {
            fps: f,
            ..Default::default()
        };
        v.validate().unwrap();
    }

    #[test]
    fn stream_profile_rules() {
        let mut p = StreamProfile {
            name: "Twitch".into(),
            service: "Twitch".into(),
            server_url: "rtmp://live.twitch.tv/app".into(),
            credential: "crest/stream/twitch".into(),
            encoder: enc(),
            audio_kbps: 160,
            auto_reconnect: true,
            reconnect_max_attempts: 20,
        };
        p.validate().unwrap();
        p.server_url = "https://example.com".into();
        assert!(p.validate().is_err());
        p.server_url = "srt://host:9000".into();
        assert_eq!(p.protocol().unwrap(), StreamProtocol::Srt);
        p.encoder.rate = RateControl::Quality { level: 20 };
        assert!(p.validate().is_err());
    }

    #[test]
    fn recording_pattern_rules() {
        let mut r = RecordingProfile {
            name: "Standard".into(),
            folder: "C:/Videos".into(),
            file_pattern: "Crest {date} {time}".into(),
            monthly_subfolders: true,
            container: Container::Mkv,
            remux_to_mp4: true,
            encoder: EncoderSettings {
                rate: RateControl::Quality { level: 20 },
                ..enc()
            },
            audio_tracks: 0b11,
            audio_kbps: 192,
        };
        r.validate().unwrap();
        r.file_pattern = "aufnahme".into();
        assert!(r.validate().is_err());
        r.file_pattern = "a:{date}".into();
        assert!(r.validate().is_err());
        assert!(Container::Mkv.crash_safe() && !Container::Mp4.crash_safe());
    }
}
