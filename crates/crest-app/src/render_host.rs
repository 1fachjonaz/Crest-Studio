//! Connects the window to the render thread: creates the preview child
//! window over the canvas area, keeps it aligned when the window moves or
//! resizes, sends every scene change to the renderer and reads its stats.
//!
//! On non-Windows systems there is no renderer; the same API reports that.

use crate::MainWindow;
use crest_core::profile::VideoSettings;
use crest_core::{ItemId, SceneCollection, SceneId, SourceId};
use std::collections::HashMap;

#[cfg(windows)]
mod imp {
    use super::*;
    use crest_render::engine::Engine;
    use crest_render::preview::PreviewWindow;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use slint::ComponentHandle;
    use std::cell::RefCell;
    use std::sync::atomic::Ordering;
    use std::sync::Arc;

    pub struct RenderHost {
        engine: Engine,
        window: RefCell<PreviewWindow>,
        sent: RefCell<Option<(i32, i32, i32, i32)>>,
    }

    fn parent_hwnd(ui: &MainWindow) -> Option<isize> {
        let wh = ui.window().window_handle();
        let handle = wh.window_handle().ok()?;
        match handle.as_raw() {
            RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
            _ => None,
        }
    }

    impl RenderHost {
        /// `Ok(None)`: the native window doesn't exist yet — try again later.
        pub fn start(ui: &MainWindow, video: &VideoSettings) -> Result<Option<RenderHost>, String> {
            let Some(parent) = parent_hwnd(ui) else {
                return Ok(None);
            };
            let engine = Engine::start(video.base.width, video.base.height, video.fps)
                .map_err(|e| e.to_string())?;
            let window = PreviewWindow::create(parent).map_err(|e| e.to_string())?;
            Ok(Some(RenderHost {
                engine,
                window: RefCell::new(window),
                sent: RefCell::new(None),
            }))
        }

        pub fn set_scene(&self, coll: &SceneCollection, scene: SceneId) {
            self.engine.set_scene(Arc::new(coll.clone()), scene);
        }

        /// Keeps the preview window on top of the canvas rectangle.
        pub fn sync_geometry(&self, ui: &MainWindow) {
            let rect = if ui.get_preview_blocked() {
                None
            } else {
                let s = ui.window().scale_factor();
                // Inside the canvas' 1 px border.
                let x = ((ui.get_canvas_x() + 1.0) * s).round() as i32;
                let y = ((ui.get_canvas_y() + 1.0) * s).round() as i32;
                let w = ((ui.get_canvas_w() - 2.0) * s).round() as i32;
                let h = ((ui.get_canvas_h() - 2.0) * s).round() as i32;
                (w > 8 && h > 8).then_some((x, y, w, h))
            };
            if *self.sent.borrow() == rect {
                return;
            }
            *self.sent.borrow_mut() = rect;
            let mut win = self.window.borrow_mut();
            match rect {
                Some((x, y, w, h)) => {
                    self.engine
                        .set_preview(Some((win.raw(), w as u32, h as u32)));
                    win.set_rect(Some((x, y, w, h)));
                    // Test aid: where the preview is on screen, for automated clicks.
                    if let (Ok(path), Some(r)) =
                        (std::env::var("CREST_GEOMETRY_FILE"), win.screen_rect())
                    {
                        let _ = std::fs::write(path, format!("{} {} {} {}", r.0, r.1, r.2, r.3));
                    }
                }
                None => {
                    win.set_rect(None);
                    self.engine.set_preview(None);
                }
            }
        }

        pub fn status(&self) -> String {
            let st = &self.engine.stats;
            let fps = st.fps_x100.load(Ordering::Relaxed) as f64 / 100.0;
            let ms = st.frame_us.load(Ordering::Relaxed) as f64 / 1000.0;
            let gpu = st.adapter.lock().unwrap().clone();
            let soft = if st.software.load(Ordering::Relaxed) {
                " (Software!)"
            } else {
                ""
            };
            format!(
                "Render {fps:.0} FPS · {} ms · {gpu}{soft}",
                format!("{ms:.2}").replace('.', ",")
            )
        }

        pub fn take_errors(&self) -> Vec<String> {
            self.engine.stats.take_errors()
        }

        pub fn source_sizes(&self) -> HashMap<SourceId, (u32, u32)> {
            self.engine.stats.source_sizes()
        }

        pub fn set_selection(&self, item: Option<ItemId>) {
            self.engine.set_selection(item);
        }
    }

    /// Native handle of the main window (0 if not available yet), e.g. as
    /// owner for dialogs.
    pub fn window_hwnd(ui: &MainWindow) -> isize {
        parent_hwnd(ui).unwrap_or(0)
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;

    pub struct RenderHost;

    impl RenderHost {
        pub fn start(
            _ui: &MainWindow,
            _video: &VideoSettings,
        ) -> Result<Option<RenderHost>, String> {
            Err("Die Vorschau gibt es nur unter Windows.".into())
        }
        pub fn set_scene(&self, _coll: &SceneCollection, _scene: SceneId) {}
        pub fn sync_geometry(&self, _ui: &MainWindow) {}
        pub fn status(&self) -> String {
            String::new()
        }
        pub fn take_errors(&self) -> Vec<String> {
            Vec::new()
        }
        pub fn source_sizes(&self) -> HashMap<SourceId, (u32, u32)> {
            HashMap::new()
        }
        pub fn set_selection(&self, _item: Option<ItemId>) {}
    }

    pub fn window_hwnd(_ui: &MainWindow) -> isize {
        0
    }
}

pub use imp::{window_hwnd, RenderHost};

/// Size of the primary monitor, to fit a new display source to the canvas.
pub fn primary_monitor_size() -> Option<(u32, u32)> {
    let adapters = crest_platform::gpu::adapters().ok()?;
    adapters
        .iter()
        .flat_map(|a| a.monitors.iter())
        .find(|m| m.left == 0 && m.top == 0)
        .map(|m| (m.width, m.height))
}
