use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SourceId(pub u64);

/// How a window-capture source finds its window again after a restart.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowMatch {
    /// Executable name, e.g. `"javaw.exe"`.
    pub executable: String,
    /// Window class, if known.
    pub class: Option<String>,
    /// Title substring, used only when executable and class are ambiguous.
    pub title: Option<String>,
}

/// RGBA colour, 8 bit per channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rgba(pub u8, pub u8, pub u8, pub u8);

/// What a source produces. The data here is configuration only; the
/// platform crates turn it into live capture.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SourceKind {
    /// A whole monitor. `None` = primary monitor.
    Display {
        monitor: Option<String>,
        capture_cursor: bool,
    },
    Window {
        target: WindowMatch,
        capture_cursor: bool,
    },
    /// Game capture; starts as Windows Graphics Capture of the game window.
    Game {
        target: WindowMatch,
    },
    Webcam {
        device_id: String,
        width: u32,
        height: u32,
        fps: u32,
    },
    Image {
        path: PathBuf,
    },
    Video {
        path: PathBuf,
        looping: bool,
        restart_on_activate: bool,
    },
    Text {
        text: String,
        font: String,
        size_px: u32,
        color: Rgba,
    },
    AudioInput {
        device_id: Option<String>,
    },
    /// Desktop audio (WASAPI loopback). `None` = default output device.
    AudioOutput {
        device_id: Option<String>,
    },
}

impl SourceKind {
    pub fn has_video(&self) -> bool {
        !matches!(
            self,
            SourceKind::AudioInput { .. } | SourceKind::AudioOutput { .. }
        )
    }

    pub fn has_audio(&self) -> bool {
        matches!(
            self,
            SourceKind::AudioInput { .. }
                | SourceKind::AudioOutput { .. }
                | SourceKind::Video { .. }
                | SourceKind::Game { .. }
        )
    }

    /// Short, stable identifier for UI icons and logs.
    pub fn type_name(&self) -> &'static str {
        match self {
            SourceKind::Display { .. } => "display",
            SourceKind::Window { .. } => "window",
            SourceKind::Game { .. } => "game",
            SourceKind::Webcam { .. } => "webcam",
            SourceKind::Image { .. } => "image",
            SourceKind::Video { .. } => "video",
            SourceKind::Text { .. } => "text",
            SourceKind::AudioInput { .. } => "audio_input",
            SourceKind::AudioOutput { .. } => "audio_output",
        }
    }
}

/// A source definition. Sources are shared: the same webcam can appear in
/// several scenes while being opened only once.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Source {
    pub id: SourceId,
    pub name: String,
    pub kind: SourceKind,
    /// Linear volume, 0.0 – 4.0 (≈ +12 dB).
    #[serde(default = "one")]
    pub volume: f32,
    #[serde(default)]
    pub muted: bool,
    /// Bit mask of audio tracks this source is mixed into (bit 0 = track 1).
    #[serde(default = "all_tracks")]
    pub tracks: u8,
}

fn one() -> f32 {
    1.0
}
fn all_tracks() -> u8 {
    0b0000_0001
}

impl Source {
    pub fn set_volume(&mut self, v: f32) {
        self.volume = if v.is_finite() {
            v.clamp(0.0, 4.0)
        } else {
            1.0
        };
    }
}
