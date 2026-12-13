//! Default names and settings for new scenes and sources.

use crest_core::source::{Rgba, SourceKind, WindowMatch};

/// `base`, or `base 2`, `base 3`, … — the first one not taken
/// (case-insensitive, like the model's own name check).
pub fn unique<'a>(base: &str, taken: impl Iterator<Item = &'a str> + Clone) -> String {
    let is_taken = |n: &str| taken.clone().any(|t| t.trim().eq_ignore_ascii_case(n));
    if !is_taken(base) {
        return base.to_owned();
    }
    (2..)
        .map(|i| format!("{base} {i}"))
        .find(|n| !is_taken(n))
        .expect("an unused name always exists")
}

fn no_window() -> WindowMatch {
    WindowMatch {
        executable: String::new(),
        class: None,
        title: None,
    }
}

/// German name of a source type (`SourceKind::type_name()`, or "group").
pub fn kind_label(kind: &str) -> &'static str {
    match kind {
        "display" => "Bildschirm",
        "window" => "Fenster",
        "game" => "Spiel",
        "webcam" => "Webcam",
        "image" => "Bild",
        "video" => "Video",
        "text" => "Text",
        "audio_input" => "Mikrofon",
        "audio_output" => "Desktop-Audio",
        "group" => "Gruppe",
        _ => "Quelle",
    }
}

/// Number for a text field: at most one decimal, German comma, no ",0".
pub fn num(v: f32) -> String {
    let r = (v * 10.0).round() / 10.0;
    let s = if r.fract() == 0.0 {
        format!("{}", r as i64)
    } else {
        format!("{r:.1}")
    };
    s.replace('.', ",")
}

/// Parses what the user typed: comma or dot, optional unit, spaces.
pub fn parse_num(s: &str) -> Option<f32> {
    let t: String = s
        .trim()
        .trim_end_matches(|c: char| c == '%' || c == '°' || c.is_alphabetic() || c.is_whitespace())
        .replace(',', ".");
    t.parse::<f32>().ok().filter(|v| v.is_finite())
}

/// German display name and initial configuration for a source type, as
/// offered in the "add source" menu. The detailed setup (which window,
/// which webcam, …) comes with the properties dialog in Stage 5.
pub fn default_source(kind: &str) -> (&'static str, SourceKind) {
    match kind {
        "display" => (
            "Bildschirm",
            SourceKind::Display {
                monitor: None,
                capture_cursor: true,
            },
        ),
        "window" => (
            "Fenster",
            SourceKind::Window {
                target: no_window(),
                capture_cursor: true,
            },
        ),
        "game" => (
            "Spiel",
            SourceKind::Game {
                target: no_window(),
            },
        ),
        "webcam" => (
            "Webcam",
            SourceKind::Webcam {
                device_id: String::new(),
                width: 1280,
                height: 720,
                fps: 30,
            },
        ),
        "image" => (
            "Bild",
            SourceKind::Image {
                path: Default::default(),
            },
        ),
        "video" => (
            "Video",
            SourceKind::Video {
                path: Default::default(),
                looping: true,
                restart_on_activate: false,
            },
        ),
        "audio_input" => ("Mikrofon", SourceKind::AudioInput { device_id: None }),
        "audio_output" => ("Desktop-Audio", SourceKind::AudioOutput { device_id: None }),
        _ => (
            "Text",
            SourceKind::Text {
                text: "Text".into(),
                font: "M PLUS 1p".into(),
                size_px: 64,
                color: Rgba(0xD9, 0xE0, 0xEB, 0xFF),
            },
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_round_trip_in_german() {
        assert_eq!(num(240.0), "240");
        assert_eq!(num(140.625), "140,6");
        assert_eq!(num(-0.04), "0");
        assert_eq!(parse_num(" 140,6 % "), Some(140.6));
        assert_eq!(parse_num("12.5px"), Some(12.5));
        assert_eq!(parse_num("-90°"), Some(-90.0));
        assert_eq!(parse_num("abc"), None);
        assert_eq!(parse_num(""), None);
    }

    #[test]
    fn unique_names() {
        let taken = ["Szene", "szene 2", "Text"];
        assert_eq!(unique("Szene", taken.iter().copied()), "Szene 3");
        assert_eq!(unique("Bild", taken.iter().copied()), "Bild");
    }

    #[test]
    fn every_menu_kind_maps_to_its_type() {
        for k in [
            "display",
            "window",
            "game",
            "webcam",
            "image",
            "video",
            "text",
            "audio_input",
            "audio_output",
        ] {
            assert_eq!(default_source(k).1.type_name(), k);
        }
    }
}
