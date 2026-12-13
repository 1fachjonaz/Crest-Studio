//! The properties panel and dragging in the preview: pure functions on the
//! scene model, so they are tested without a window or GPU.

use crate::names::{kind_label, num, parse_num};
use crate::Props;
use crest_core::layout::{draw_bounds, hit_test, render_list, snap_offset, Affine};
use crest_core::{ItemId, ItemKind, SceneCollection, SceneId, SourceId, SourceKind, Transform};
use std::collections::HashMap;

/// Open windows for the window/game picker.
pub fn window_list() -> Vec<crest_platform::window_list::WindowInfo> {
    crest_platform::window_list::list_windows().unwrap_or_default()
}

/// What a saved window target looks like to the user.
fn target_text(t: &crest_core::source::WindowMatch) -> String {
    match (&t.title, t.executable.is_empty()) {
        (None, true) => "Noch kein Fenster gewählt.".into(),
        (Some(title), true) => format!("Gewählt: {title}"),
        (None, false) => format!("Gewählt: {}", t.executable),
        (Some(title), false) => format!("Gewählt: {title} — {}", t.executable),
    }
}

/// Saved target for a picked window. The handle is not stored: it changes
/// every time the program starts.
pub fn target_for(w: &crest_platform::window_list::WindowInfo) -> crest_core::source::WindowMatch {
    crest_core::source::WindowMatch {
        executable: w.executable.clone(),
        class: Some(w.class.clone()),
        title: Some(w.title.clone()),
    }
}

fn window_index(
    windows: &[crest_platform::window_list::WindowInfo],
    t: &crest_core::source::WindowMatch,
) -> i32 {
    if t.executable.is_empty() && t.title.is_none() {
        return -1;
    }
    crest_platform::window_list::best_match(
        windows,
        &t.executable,
        t.class.as_deref(),
        t.title.as_deref(),
    )
    .map(|i| i as i32)
    .unwrap_or(-1)
}

/// Monitor choices for the dropdown: `None` = primary monitor.
pub type MonitorList = Vec<(Option<String>, String)>;

pub fn monitor_list() -> MonitorList {
    let mut list = vec![(None, "Hauptmonitor".to_owned())];
    if let Ok(adapters) = crest_platform::gpu::adapters() {
        for m in adapters.iter().flat_map(|a| a.monitors.iter()) {
            let number = m.device_name.trim_start_matches(r"\\.\DISPLAY");
            let primary = if m.left == 0 && m.top == 0 {
                " (Haupt)"
            } else {
                ""
            };
            list.push((
                Some(m.device_name.clone()),
                format!("Monitor {number} · {} × {}{primary}", m.width, m.height),
            ));
        }
    }
    list
}

pub fn build(
    coll: &SceneCollection,
    scene: SceneId,
    selected: Option<ItemId>,
    sizes: &HashMap<SourceId, (u32, u32)>,
    monitors: &MonitorList,
    windows: &[crest_platform::window_list::WindowInfo],
) -> Props {
    let Some(item) = selected.and_then(|id| coll.item(scene, id).ok()) else {
        return Props {
            monitor_index: -1,
            window_index: -1,
            ..Default::default()
        };
    };
    let t = &item.transform;
    let mut p = Props {
        has_item: true,
        locked: item.locked,
        x: num(t.x).into(),
        y: num(t.y).into(),
        sw: num(t.scale_x * 100.0).into(),
        sh: num(t.scale_y * 100.0).into(),
        rot: num(t.rotation_deg).into(),
        cl: t.crop.left.to_string().into(),
        ct: t.crop.top.to_string().into(),
        cr: t.crop.right.to_string().into(),
        cb: t.crop.bottom.to_string().into(),
        monitor_index: -1,
        window_index: -1,
        ..Default::default()
    };
    match &item.kind {
        ItemKind::Group { name, .. } => {
            p.is_group = true;
            p.name = name.as_str().into();
            p.kind = "group".into();
            p.kind_label = kind_label("group").into();
        }
        ItemKind::Source { source } => {
            if let Ok(src) = coll.source(*source) {
                p.name = src.name.as_str().into();
                p.kind = src.kind.type_name().into();
                p.kind_label = kind_label(src.kind.type_name()).into();
                match &src.kind {
                    SourceKind::Display {
                        monitor,
                        capture_cursor,
                    } => {
                        p.cursor = *capture_cursor;
                        p.monitor_index = monitors
                            .iter()
                            .position(|(m, _)| m == monitor)
                            .map(|i| i as i32)
                            .unwrap_or(-1);
                    }
                    SourceKind::Image { path } => p.path = path.to_string_lossy().as_ref().into(),
                    SourceKind::Window {
                        target,
                        capture_cursor,
                    } => {
                        p.cursor = *capture_cursor;
                        p.target_text = target_text(target).into();
                        p.window_index = window_index(windows, target);
                    }
                    SourceKind::Game { target } => {
                        p.target_text = target_text(target).into();
                        p.window_index = window_index(windows, target);
                    }
                    _ => {}
                }
            }
            if let Some((w, h)) = sizes.get(source) {
                p.size_text = format!("{w} × {h} px").into();
            }
        }
    }
    p
}

/// Applies one edited field of the properties panel. The error is shown
/// to the user as is.
pub fn apply_field(t: &mut Transform, field: &str, raw: &str) -> Result<(), String> {
    let v = parse_num(raw).ok_or_else(|| format!("„{}“ ist keine Zahl.", raw.trim()))?;
    let crop = |v: f32| -> Result<u32, String> {
        if (0.0..=16384.0).contains(&v) {
            Ok(v.round() as u32)
        } else {
            Err("Zuschnitt muss zwischen 0 und 16384 px liegen.".into())
        }
    };
    let scale = |v: f32| -> Result<f32, String> {
        if (1.0..=10_000.0).contains(&v.abs()) {
            Ok(v / 100.0)
        } else {
            Err("Größe muss zwischen 1 % und 10000 % liegen (negativ = gespiegelt).".into())
        }
    };
    match field {
        "x" => t.x = v,
        "y" => t.y = v,
        "sw" => t.scale_x = scale(v)?,
        "sh" => t.scale_y = scale(v)?,
        "rot" => t.set_rotation(v),
        "cl" => t.crop.left = crop(v)?,
        "ct" => t.crop.top = crop(v)?,
        "cr" => t.crop.right = crop(v)?,
        "cb" => t.crop.bottom = crop(v)?,
        other => return Err(format!("unbekanntes Feld {other}")),
    }
    Ok(())
}

/// Canvas pixels within which an edge or centre snaps (≈ 6 px in a
/// half-size preview).
pub const SNAP_RANGE: f32 = 12.0;

/// A move in progress in the preview.
pub struct Drag {
    pub item: ItemId,
    start: (f32, f32),
    orig: (f32, f32),
    /// Inverse of the enclosing groups' matrix (translation ignored).
    inv_parent: Affine,
    bounds: (f32, f32, f32, f32),
    pub moved: bool,
}

/// Mouse down at canvas `(x, y)`: the item under the pointer (top-most)
/// and, unless it is locked, a drag for it.
pub fn press(
    coll: &SceneCollection,
    scene: SceneId,
    sizes: &HashMap<SourceId, (u32, u32)>,
    x: f32,
    y: f32,
) -> (Option<ItemId>, Option<Drag>) {
    let Ok(draws) = render_list(coll, scene, |id| sizes.get(&id).copied()) else {
        return (None, None);
    };
    let Some(i) = hit_test(&draws, x, y) else {
        return (None, None);
    };
    let d = &draws[i];
    let locked = coll.item(scene, d.item).map(|it| it.locked).unwrap_or(true);
    if locked {
        return (Some(d.item), None);
    }
    let t = &coll.item(scene, d.item).expect("hit item exists").transform;
    let drag = d.parent.inverse().map(|inv_parent| Drag {
        item: d.item,
        start: (x, y),
        orig: (t.x, t.y),
        inv_parent,
        bounds: draw_bounds(d),
        moved: false,
    });
    (Some(d.item), drag)
}

impl Drag {
    /// Pointer now at canvas `(x, y)`: moves the item, snapping its edges
    /// and centre to the canvas edges and centre.
    pub fn update(
        &mut self,
        coll: &mut SceneCollection,
        scene: SceneId,
        x: f32,
        y: f32,
        canvas: (f32, f32),
    ) {
        let (mut dx, mut dy) = (x - self.start.0, y - self.start.1);
        if !self.moved && dx.abs() < 1.0 && dy.abs() < 1.0 {
            return; // a click, not a drag
        }
        self.moved = true;
        let b = self.bounds;
        let (sx, sy) = snap_offset(
            (b.0 + dx, b.1 + dy, b.2 + dx, b.3 + dy),
            canvas.0,
            canvas.1,
            SNAP_RANGE,
        );
        dx += sx;
        dy += sy;
        let m = self.inv_parent;
        let (lx, ly) = (m.a * dx + m.c * dy, m.b * dx + m.d * dy);
        if let Ok(it) = coll.item_mut(scene, self.item) {
            it.transform.x = (self.orig.0 + lx).round();
            it.transform.y = (self.orig.1 + ly).round();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crest_core::source::Rgba;

    fn setup() -> (SceneCollection, SceneId, SourceId, ItemId) {
        let mut c = SceneCollection::new("C", "S").unwrap();
        let s = c.active_scene();
        let text = SourceKind::Text {
            text: "t".into(),
            font: "f".into(),
            size_px: 1,
            color: Rgba(0, 0, 0, 0),
        };
        let src = c.add_source("T", text).unwrap();
        let it = c.add_item(s, src).unwrap();
        c.item_mut(s, it).unwrap().transform.x = 400.0;
        c.item_mut(s, it).unwrap().transform.y = 300.0;
        (c, s, src, it)
    }

    #[test]
    fn fields_parse_and_validate() {
        let mut t = Transform::default();
        apply_field(&mut t, "sw", "50 %").unwrap();
        assert_eq!(t.scale_x, 0.5);
        apply_field(&mut t, "rot", "-90").unwrap();
        assert_eq!(t.rotation_deg, 270.0);
        apply_field(&mut t, "cl", "12,4").unwrap();
        assert_eq!(t.crop.left, 12);
        assert!(apply_field(&mut t, "sw", "0").is_err());
        assert!(apply_field(&mut t, "ct", "-5").is_err());
        assert!(apply_field(&mut t, "x", "links").is_err());
        assert_eq!(t.scale_x, 0.5, "failed edits change nothing");
    }

    #[test]
    fn drag_moves_and_snaps() {
        let (mut c, s, src, it) = setup();
        let sizes = HashMap::from([(src, (100, 100))]);
        let (hit, drag) = press(&c, s, &sizes, 450.0, 350.0);
        assert_eq!(hit, Some(it));
        let mut drag = drag.unwrap();
        drag.update(&mut c, s, 550.0, 360.0, (1920.0, 1080.0));
        let t = c.item(s, it).unwrap().transform;
        assert_eq!((t.x, t.y), (500.0, 310.0));
        // Left edge comes within 12 px of the canvas edge → snaps to 0.
        drag.update(&mut c, s, 55.0, 350.0, (1920.0, 1080.0));
        assert_eq!(c.item(s, it).unwrap().transform.x, 0.0);
        assert!(drag.moved);
    }

    #[test]
    fn locked_items_select_but_do_not_drag() {
        let (mut c, s, src, it) = setup();
        c.item_mut(s, it).unwrap().locked = true;
        let sizes = HashMap::from([(src, (100, 100))]);
        let (hit, drag) = press(&c, s, &sizes, 450.0, 350.0);
        assert_eq!(hit, Some(it));
        assert!(drag.is_none());
        assert_eq!(press(&c, s, &sizes, 10.0, 10.0).0, None);
    }

    #[test]
    fn drag_inside_a_scaled_group() {
        let (mut c, s, src, it) = setup();
        let g = c.group_items(s, &[it], "G").unwrap();
        c.item_mut(s, g).unwrap().transform.scale_x = 2.0;
        c.item_mut(s, g).unwrap().transform.scale_y = 2.0;
        let sizes = HashMap::from([(src, (100, 100))]);
        // Item now covers canvas 800..1000 × 600..800.
        let (_, drag) = press(&c, s, &sizes, 900.0, 700.0);
        let mut drag = drag.unwrap();
        drag.update(&mut c, s, 1000.0, 700.0, (1920.0, 1080.0));
        // 100 canvas px = 50 px inside the 2× group.
        assert_eq!(c.item(s, it).unwrap().transform.x, 450.0);
    }

    #[test]
    fn props_for_display_source() {
        let mut c = SceneCollection::new("C", "S").unwrap();
        let s = c.active_scene();
        let src = c
            .add_source(
                "Screen",
                SourceKind::Display {
                    monitor: Some(r"\\.\DISPLAY2".into()),
                    capture_cursor: true,
                },
            )
            .unwrap();
        let it = c.add_item(s, src).unwrap();
        let monitors: MonitorList = vec![
            (None, "Haupt".into()),
            (Some(r"\\.\DISPLAY2".into()), "2".into()),
        ];
        let p = build(
            &c,
            s,
            Some(it),
            &HashMap::from([(src, (2560, 1440))]),
            &monitors,
            &[],
        );
        assert!(p.has_item && !p.is_group && p.cursor);
        assert_eq!(p.monitor_index, 1);
        assert_eq!(p.size_text.as_str(), "2560 × 1440 px");
        assert_eq!(p.sw.as_str(), "100");
        assert!(!build(&c, s, None, &HashMap::new(), &monitors, &[]).has_item);
    }

    #[test]
    fn props_for_window_source_find_the_running_window() {
        use crest_platform::window_list::WindowInfo;
        let mut c = SceneCollection::new("C", "S").unwrap();
        let s = c.active_scene();
        let wins = vec![
            WindowInfo {
                hwnd: 1,
                title: "Editor".into(),
                class: "Notepad".into(),
                executable: "notepad.exe".into(),
            },
            WindowInfo {
                hwnd: 2,
                title: "Minecraft 1.21".into(),
                class: "GLFW30".into(),
                executable: "javaw.exe".into(),
            },
        ];
        let target = target_for(&wins[1]);
        let src = c.add_source("Spiel", SourceKind::Game { target }).unwrap();
        let it = c.add_item(s, src).unwrap();
        let p = build(&c, s, Some(it), &HashMap::new(), &vec![], &wins);
        assert_eq!(p.window_index, 1);
        assert_eq!(
            p.target_text.as_str(),
            "Gewählt: Minecraft 1.21 — javaw.exe"
        );
        // Not running any more: no list entry, but the saved target is still shown.
        let p = build(&c, s, Some(it), &HashMap::new(), &vec![], &wins[..1]);
        assert_eq!(p.window_index, -1);
        assert!(p.target_text.contains("Minecraft"));
    }
}
