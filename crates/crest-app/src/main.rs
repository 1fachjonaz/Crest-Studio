// Release builds start without a console window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod names;
mod props;
mod render_host;
mod store;

slint::include_modules!();

use crest_core::profile::VideoSettings;
use crest_core::{CoreError, ItemId, ItemKind, SceneCollection, SceneId};
use render_host::RenderHost;
use slint::{ComponentHandle, Model, ModelRc, SharedString, Timer, TimerMode, VecModel};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;
use store::Store;

struct App {
    store: Store,
    video: VideoSettings,
    selected_item: Option<ItemId>,
    monitors: props::MonitorList,
    windows: Vec<crest_platform::window_list::WindowInfo>,
    drag: Option<props::Drag>,
}

impl App {
    fn coll(&self) -> &SceneCollection {
        &self.store.collection
    }
    fn coll_mut(&mut self) -> &mut SceneCollection {
        &mut self.store.collection
    }
}

/// Shared handle used by every UI callback.
#[derive(Clone)]
struct Ctl {
    app: Rc<RefCell<App>>,
    ui: slint::Weak<MainWindow>,
    toast_timer: Rc<Timer>,
    scene_model: Rc<VecModel<SceneRow>>,
    item_model: Rc<VecModel<ItemRow>>,
    render: Rc<RefCell<Option<RenderHost>>>,
}

/// Updates a list model row by row. Replacing the whole model would rebuild
/// every row element — that kills hover state and double-clicks.
fn sync<T: Clone + PartialEq + 'static>(model: &VecModel<T>, rows: Vec<T>) {
    let old = model.row_count();
    for (i, row) in rows.iter().enumerate() {
        if i < old {
            if model.row_data(i).as_ref() != Some(row) {
                model.set_row_data(i, row.clone());
            }
        } else {
            model.push(row.clone());
        }
    }
    for i in (rows.len()..old).rev() {
        model.remove(i);
    }
}

fn sid(id: i32) -> SceneId {
    SceneId(id.max(0) as u64)
}
fn iid(id: i32) -> ItemId {
    ItemId(id.max(0) as u64)
}

/// German, user-facing text for model errors.
fn describe(e: &CoreError) -> String {
    match e {
        CoreError::EmptyName => "Der Name darf nicht leer sein.".into(),
        CoreError::DuplicateName { kind, name } => {
            let what = if *kind == "scene" {
                "eine Szene"
            } else {
                "eine Quelle"
            };
            format!("Es gibt schon {what} mit dem Namen „{name}“.")
        }
        CoreError::LastScene => "Die letzte Szene kann nicht gelöscht werden.".into(),
        CoreError::Invalid(msg) => msg.clone(),
        other => format!("Fehler: {other}"),
    }
}

impl Ctl {
    fn toast(&self, text: &str, warning: bool) {
        let Some(ui) = self.ui.upgrade() else { return };
        ui.set_toast_text(text.into());
        ui.set_toast_warning(warning);
        let weak = self.ui.clone();
        let secs = if warning { 8 } else { 5 };
        self.toast_timer.start(
            TimerMode::SingleShot,
            Duration::from_secs(secs),
            move || {
                if let Some(ui) = weak.upgrade() {
                    ui.set_toast_text(SharedString::new());
                }
            },
        );
    }

    /// Runs a change against the model, then saves and refreshes the UI.
    fn act(&self, f: impl FnOnce(&mut App) -> crest_core::Result<()>) {
        let result = f(&mut self.app.borrow_mut());
        match result {
            Ok(()) => {
                let save = self.app.borrow_mut().store.save();
                if let Some(ui) = self.ui.upgrade() {
                    match save {
                        Ok(true) => {
                            ui.set_save_ok(true);
                            ui.set_save_text("Gespeichert".into());
                        }
                        Ok(false) => {
                            ui.set_save_ok(false);
                            ui.set_save_text("Schreibgeschützt".into());
                        }
                        Err(e) => {
                            ui.set_save_ok(false);
                            ui.set_save_text("Speichern fehlgeschlagen".into());
                            self.toast(&format!("Konnte nicht speichern: {e}"), true);
                        }
                    }
                }
                self.refresh();
            }
            Err(e) => self.toast(&describe(&e), true),
        }
    }

    fn sizes(&self) -> HashMap<crest_core::SourceId, (u32, u32)> {
        self.render
            .borrow()
            .as_ref()
            .map(|r| r.source_sizes())
            .unwrap_or_default()
    }

    /// Changes the selected item's transform (no save — callers use `act`).
    fn edit_selected(&self, f: impl FnOnce(&mut crest_core::Transform) -> Result<(), String>) {
        self.act(|a| {
            let scene = a.coll().active_scene();
            let Some(sel) = a.selected_item else {
                return Ok(());
            };
            let it = a.coll_mut().item_mut(scene, sel)?;
            f(&mut it.transform).map_err(CoreError::Invalid)
        });
    }

    /// Changes the selected item's source configuration.
    fn edit_source(&self, f: impl FnOnce(&mut crest_core::SourceKind)) {
        self.act(|a| {
            let scene = a.coll().active_scene();
            let Some(sel) = a.selected_item else {
                return Ok(());
            };
            let Some(src) = a.coll().item(scene, sel)?.source() else {
                return Ok(());
            };
            f(&mut a.coll_mut().source_mut(src)?.kind);
            Ok(())
        });
    }

    fn selected_is_window(&self) -> bool {
        let a = self.app.borrow();
        let scene = a.coll().active_scene();
        a.selected_item
            .and_then(|i| a.coll().item(scene, i).ok()?.source())
            .and_then(|s| a.coll().source(s).ok())
            .is_some_and(|s| {
                matches!(
                    s.kind,
                    crest_core::SourceKind::Window { .. } | crest_core::SourceKind::Game { .. }
                )
            })
    }

    /// Re-reads the list of open windows for the window/game picker.
    fn reload_windows(&self) {
        let list = props::window_list();
        if let Some(ui) = self.ui.upgrade() {
            let labels: Vec<SharedString> = list.iter().map(|w| w.label().into()).collect();
            ui.set_windows(ModelRc::new(VecModel::from(labels)));
        }
        self.app.borrow_mut().windows = list;
        self.refresh();
    }

    fn refresh(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let sizes = self.sizes();
        let mut app = self.app.borrow_mut();
        let active = app.coll().active_scene();

        // Drop a selection that no longer exists (scene switched, item removed).
        if let Some(sel) = app.selected_item {
            if app.coll().item(active, sel).is_err() {
                app.selected_item = None;
            }
        }

        let c = app.coll();
        let scenes: Vec<SceneRow> = c
            .scenes()
            .iter()
            .map(|s| SceneRow {
                id: s.id.0 as i32,
                name: s.name.as_str().into(),
            })
            .collect();

        let mut rows = Vec::new();
        if let Ok(scene) = c.scene(active) {
            flatten(c, &scene.items, 0, &mut rows);
        }
        let total_items = rows.len();

        ui.set_collection_name(c.name.as_str().into());
        sync(&self.scene_model, scenes);
        ui.set_active_scene(active.0 as i32);
        sync(&self.item_model, rows);
        ui.set_selected_item(app.selected_item.map(|i| i.0 as i32).unwrap_or(-1));
        ui.set_counts_text(
            format!(
                "{} Szenen · {} Quellen · {} in dieser Szene",
                c.scenes().len(),
                c.sources().len(),
                total_items
            )
            .into(),
        );
        ui.set_props(props::build(
            c,
            active,
            app.selected_item,
            &sizes,
            &app.monitors,
            &app.windows,
        ));
        if let Some(r) = self.render.borrow().as_ref() {
            r.set_scene(c, active);
            r.set_selection(app.selected_item);
        }
        let v = &app.video;
        ui.set_canvas_width(v.base.width as i32);
        ui.set_canvas_height(v.base.height as i32);
        ui.set_canvas_info(
            format!(
                "{} × {} · {} FPS",
                v.base.width,
                v.base.height,
                format_fps(v.fps.as_f64())
            )
            .into(),
        );
    }
}

fn format_fps(f: f64) -> String {
    if (f - f.round()).abs() < 1e-6 {
        format!("{}", f as u32)
    } else {
        format!("{f:.2}").replace('.', ",")
    }
}

/// Source list shows the top-most item first, groups indented.
fn flatten(c: &SceneCollection, items: &[crest_core::Item], depth: i32, out: &mut Vec<ItemRow>) {
    for it in items.iter().rev() {
        match &it.kind {
            ItemKind::Source { source } => {
                let (name, kind) = c
                    .source(*source)
                    .map(|s| (s.name.clone(), s.kind.type_name()))
                    .unwrap_or_else(|_| ("(fehlt)".into(), "window"));
                out.push(ItemRow {
                    id: it.id.0 as i32,
                    name: name.into(),
                    kind: kind.into(),
                    visible: it.visible,
                    locked: it.locked,
                    depth,
                });
            }
            ItemKind::Group { name, children } => {
                out.push(ItemRow {
                    id: it.id.0 as i32,
                    name: name.as_str().into(),
                    kind: "group".into(),
                    visible: it.visible,
                    locked: it.locked,
                    depth,
                });
                flatten(c, children, depth + 1, out);
            }
        }
    }
}

fn mb(bytes: u64) -> String {
    format!("{:.1}", bytes as f64 / (1024.0 * 1024.0)).replace('.', ",")
}

fn update_ram(ui: &MainWindow) {
    let text = match crest_platform::process::memory() {
        Ok(m) => format!(
            "RAM {} MB privat · {} MB Arbeitssatz",
            mb(m.private),
            mb(m.working_set)
        ),
        Err(_) => "RAM –".into(),
    };
    ui.set_ram_text(text.into());
}

fn main() -> Result<(), slint::PlatformError> {
    let (store, notice) = Store::open(store::default_path());
    let ui = MainWindow::new()?;
    let ctl = Ctl {
        app: Rc::new(RefCell::new(App {
            store,
            video: VideoSettings::default(),
            selected_item: None,
            monitors: props::monitor_list(),
            windows: Vec::new(),
            drag: None,
        })),
        ui: ui.as_weak(),
        toast_timer: Rc::new(Timer::default()),
        scene_model: Rc::new(VecModel::default()),
        item_model: Rc::new(VecModel::default()),
        render: Rc::new(RefCell::new(None)),
    };
    ui.set_scenes(ModelRc::from(ctl.scene_model.clone()));
    ui.set_items(ModelRc::from(ctl.item_model.clone()));
    let labels: Vec<SharedString> = ctl
        .app
        .borrow()
        .monitors
        .iter()
        .map(|(_, l)| l.as_str().into())
        .collect();
    ui.set_monitors(ModelRc::new(VecModel::from(labels)));
    ui.set_save_ok(ctl.app.borrow().store.can_save());
    ui.set_save_text(
        if ctl.app.borrow().store.can_save() {
            "Bereit"
        } else {
            "Schreibgeschützt"
        }
        .into(),
    );
    ctl.refresh();
    if let Some(n) = notice {
        ctl.toast(&n, true);
    }

    // ---- scenes ----
    let c = ctl.clone();
    ui.on_select_scene(move |id| {
        if c.app.borrow().coll().active_scene() != sid(id) {
            c.act(|a| a.coll_mut().set_active_scene(sid(id)));
        }
    });
    let c = ctl.clone();
    ui.on_add_scene(move || {
        c.act(|a| {
            let name = names::unique("Szene", a.coll().scenes().iter().map(|s| s.name.as_str()));
            let id = a.coll_mut().add_scene(&name)?;
            a.coll_mut().set_active_scene(id)
        })
    });
    let c = ctl.clone();
    ui.on_rename_scene(move |id, name| c.act(|a| a.coll_mut().rename_scene(sid(id), &name)));
    let c = ctl.clone();
    ui.on_duplicate_scene(move |id| {
        c.act(|a| {
            let base = a.coll().scene(sid(id))?.name.clone();
            let name = names::unique(
                &format!("{base} Kopie"),
                a.coll().scenes().iter().map(|s| s.name.as_str()),
            );
            let new = a.coll_mut().duplicate_scene(sid(id), &name)?;
            a.coll_mut().set_active_scene(new)
        })
    });
    let c = ctl.clone();
    ui.on_remove_scene(move |id| c.act(|a| a.coll_mut().remove_scene(sid(id))));
    let c = ctl.clone();
    ui.on_move_scene(move |id, delta| {
        c.act(|a| {
            let idx = a
                .coll()
                .scenes()
                .iter()
                .position(|s| s.id == sid(id))
                .unwrap_or(0);
            let to = (idx as i64 + delta as i64).max(0) as usize;
            a.coll_mut().move_scene(sid(id), to)
        })
    });

    // ---- items / sources ----
    let c = ctl.clone();
    ui.on_select_item(move |id| {
        if c.app.borrow().selected_item != Some(iid(id)) {
            c.app.borrow_mut().selected_item = Some(iid(id));
            if c.selected_is_window() {
                c.reload_windows();
            } else {
                c.refresh();
            }
        }
    });
    let c = ctl.clone();
    ui.on_add_source(move |kind| {
        c.act(|a| {
            let (base, k) = names::default_source(&kind);
            let name = names::unique(base, a.coll().sources().iter().map(|s| s.name.as_str()));
            let scene = a.coll().active_scene();
            let is_display = matches!(k, crest_core::SourceKind::Display { .. });
            let src = a.coll_mut().add_source(&name, k)?;
            let item = a.coll_mut().add_item(scene, src)?;
            if is_display {
                // Fill the canvas with the monitor, keeping its aspect ratio.
                if let Some((mw, mh)) = render_host::primary_monitor_size() {
                    let (cw, ch) = (a.video.base.width, a.video.base.height);
                    a.coll_mut()
                        .item_mut(scene, item)?
                        .transform
                        .fit_to(mw, mh, cw, ch);
                }
            }
            a.selected_item = Some(item);
            Ok(())
        });
        if c.selected_is_window() {
            c.reload_windows();
        }
    });
    let c = ctl.clone();
    ui.on_rename_item(move |id, name| {
        c.act(|a| {
            let scene = a.coll().active_scene();
            let item = a.coll().item(scene, iid(id))?.clone();
            match item.kind {
                ItemKind::Source { source } => a.coll_mut().rename_source(source, &name),
                ItemKind::Group { .. } => {
                    let n = name.trim();
                    if n.is_empty() {
                        return Err(CoreError::EmptyName);
                    }
                    if let ItemKind::Group { name: g, .. } =
                        &mut a.coll_mut().item_mut(scene, iid(id))?.kind
                    {
                        *g = n.to_owned();
                    }
                    Ok(())
                }
            }
        })
    });
    let c = ctl.clone();
    ui.on_remove_item(move |id| {
        c.act(|a| {
            let scene = a.coll().active_scene();
            let source = a.coll().item(scene, iid(id))?.source();
            a.coll_mut().remove_item(scene, iid(id))?;
            // A source that no scene shows anymore is deleted too.
            if let Some(s) = source {
                if a.coll().scenes_using(s) == 0 {
                    a.coll_mut().remove_source(s)?;
                }
            }
            a.selected_item = None;
            Ok(())
        })
    });
    let c = ctl.clone();
    ui.on_move_item(move |id, delta| {
        c.act(|a| {
            let scene = a.coll().active_scene();
            a.coll_mut().move_item(scene, iid(id), delta as isize)
        })
    });
    let c = ctl.clone();
    ui.on_toggle_visible(move |id| {
        c.act(|a| {
            let scene = a.coll().active_scene();
            let it = a.coll_mut().item_mut(scene, iid(id))?;
            it.visible = !it.visible;
            Ok(())
        })
    });
    let c = ctl.clone();
    ui.on_toggle_locked(move |id| {
        c.act(|a| {
            let scene = a.coll().active_scene();
            let it = a.coll_mut().item_mut(scene, iid(id))?;
            it.locked = !it.locked;
            Ok(())
        })
    });
    let c = ctl.clone();
    ui.on_dismiss_toast(move || {
        c.toast_timer.stop();
        if let Some(ui) = c.ui.upgrade() {
            ui.set_toast_text(SharedString::new());
        }
    });

    // ---- properties panel ----
    let c = ctl.clone();
    ui.on_set_field(move |field, value| c.edit_selected(|t| props::apply_field(t, &field, &value)));
    let c = ctl.clone();
    ui.on_reset_item(move || {
        c.edit_selected(|t| {
            *t = crest_core::Transform::default();
            Ok(())
        })
    });
    let c = ctl.clone();
    ui.on_fit_item(move || {
        let sizes = c.sizes();
        let (cw, ch) = {
            let a = c.app.borrow();
            (a.video.base.width, a.video.base.height)
        };
        c.act(|a| {
            let scene = a.coll().active_scene();
            let Some(sel) = a.selected_item else {
                return Ok(());
            };
            let src = a.coll().item(scene, sel)?.source();
            let Some((w, h)) = src.and_then(|s| sizes.get(&s).copied()) else {
                return Err(CoreError::Invalid(
                    "Die Quelle liefert noch kein Bild – ihre Größe ist noch unbekannt.".into(),
                ));
            };
            a.coll_mut()
                .item_mut(scene, sel)?
                .transform
                .fit_to(w, h, cw, ch);
            Ok(())
        });
    });
    let c = ctl.clone();
    ui.on_pick_image(move || {
        let Some(ui) = c.ui.upgrade() else { return };
        let owner = render_host::window_hwnd(&ui);
        match crest_platform::dialog::open_file(
            owner,
            "Bild auswählen",
            "Bilder",
            crest_platform::dialog::IMAGE_PATTERNS,
        ) {
            Ok(Some(path)) => c.edit_source(|k| {
                if let crest_core::SourceKind::Image { path: p } = k {
                    *p = path;
                }
            }),
            Ok(None) => {}
            Err(e) => c.toast(&format!("Datei-Dialog: {e}"), true),
        }
    });
    let c = ctl.clone();
    ui.on_set_monitor(move |i| {
        let choice = c
            .app
            .borrow()
            .monitors
            .get(i.max(0) as usize)
            .map(|(m, _)| m.clone());
        if let Some(m) = choice {
            c.edit_source(|k| {
                if let crest_core::SourceKind::Display { monitor, .. } = k {
                    *monitor = m;
                }
            });
        }
    });
    let c = ctl.clone();
    ui.on_set_cursor(move |on| {
        c.edit_source(|k| match k {
            crest_core::SourceKind::Display { capture_cursor, .. }
            | crest_core::SourceKind::Window { capture_cursor, .. } => *capture_cursor = on,
            _ => {}
        })
    });
    let c = ctl.clone();
    ui.on_refresh_windows(move || c.reload_windows());
    let c = ctl.clone();
    ui.on_set_window(move |i| {
        let picked = c
            .app
            .borrow()
            .windows
            .get(i.max(0) as usize)
            .map(props::target_for);
        if let Some(t) = picked {
            c.edit_source(|k| match k {
                crest_core::SourceKind::Window { target, .. }
                | crest_core::SourceKind::Game { target } => *target = t,
                _ => {}
            });
        }
    });

    // ---- preview: click selects, drag moves ----
    let c = ctl.clone();
    ui.on_preview_press(move |x, y| {
        let sizes = c.sizes();
        {
            let mut a = c.app.borrow_mut();
            let scene = a.coll().active_scene();
            let (hit, drag) = props::press(a.coll(), scene, &sizes, x, y);
            a.selected_item = hit;
            a.drag = drag;
        }
        c.refresh();
    });
    let c = ctl.clone();
    ui.on_preview_drag(move |x, y| {
        {
            let mut a = c.app.borrow_mut();
            let Some(mut drag) = a.drag.take() else {
                return;
            };
            let scene = a.coll().active_scene();
            let canvas = (a.video.base.width as f32, a.video.base.height as f32);
            drag.update(a.coll_mut(), scene, x, y, canvas);
            a.drag = Some(drag);
        }
        c.refresh();
    });
    let c = ctl.clone();
    ui.on_preview_release(move || {
        let drag = c.app.borrow_mut().drag.take();
        if drag.is_some_and(|d| d.moved) {
            c.act(|_| Ok(())); // save the new position
        }
    });

    // ---- status bar: RAM, render stats and source errors, every second ----
    update_ram(&ui);
    let stats_timer = Timer::default();
    let c = ctl.clone();
    stats_timer.start(TimerMode::Repeated, Duration::from_secs(1), move || {
        let Some(ui) = c.ui.upgrade() else { return };
        update_ram(&ui);
        let errors = match c.render.borrow().as_ref() {
            Some(r) => {
                ui.set_render_text(r.status().into());
                r.take_errors()
            }
            None => Vec::new(),
        };
        if let Some(last) = errors.last() {
            c.toast(last, true);
        }
    });

    // ---- preview: start once the native window exists, then keep it aligned ----
    let preview_timer = Timer::default();
    let c = ctl.clone();
    let mut start_failed = false;
    preview_timer.start(TimerMode::Repeated, Duration::from_millis(30), move || {
        let Some(ui) = c.ui.upgrade() else { return };
        if c.render.borrow().is_none() && !start_failed {
            let video = c.app.borrow().video.clone();
            match RenderHost::start(&ui, &video) {
                Ok(Some(host)) => {
                    *c.render.borrow_mut() = Some(host);
                    ui.set_preview_message(SharedString::new());
                    c.refresh(); // sends the current scene
                }
                Ok(None) => {} // window not created yet
                Err(e) => {
                    start_failed = true;
                    ui.set_preview_message(format!("Vorschau nicht verfügbar: {e}").into());
                }
            }
        }
        if let Some(r) = c.render.borrow().as_ref() {
            r.sync_geometry(&ui);
        }
    });

    // ---- developer aid: CREST_SCREENSHOT=file.ppm saves one frame, then quits ----
    let shot_timer = Timer::default();
    if let Ok(path) = std::env::var("CREST_SCREENSHOT") {
        let weak = ui.as_weak();
        let delay = std::env::var("CREST_SCREENSHOT_DELAY_MS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1500);
        let c = ctl.clone();
        shot_timer.start(
            TimerMode::SingleShot,
            Duration::from_millis(delay),
            move || {
                if let Some(r) = c.render.borrow().as_ref() {
                    eprintln!("render: {}", r.status());
                    for e in r.take_errors() {
                        eprintln!("source error: {e}");
                    }
                }
                if let Some(ui) = weak.upgrade() {
                    eprintln!("preview message: {:?}", ui.get_preview_message().as_str());
                    update_ram(&ui);
                    match ui.window().take_snapshot() {
                        Ok(buf) => {
                            let mut ppm =
                                format!("P6\n{} {}\n255\n", buf.width(), buf.height()).into_bytes();
                            for p in buf.as_slice() {
                                ppm.extend_from_slice(&[p.r, p.g, p.b]);
                            }
                            if let Err(e) = std::fs::write(&path, ppm) {
                                eprintln!("screenshot failed: {e}");
                            }
                        }
                        Err(e) => eprintln!("screenshot failed: {e}"),
                    }
                    if let Ok(m) = crest_platform::process::memory() {
                        eprintln!(
                            "memory: private={} MB working_set={} MB",
                            mb(m.private),
                            mb(m.working_set)
                        );
                    }
                    let _ = slint::quit_event_loop();
                }
            },
        );
    }

    ui.show()?;
    slint::run_event_loop()?;
    // Stop rendering and remove the preview window before the main window goes.
    ctl.render.borrow_mut().take();
    ui.hide()
}
