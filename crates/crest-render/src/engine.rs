//! The render thread: keeps capture sources alive, composes the active
//! scene into the canvas at the configured frame rate and presents it to the
//! preview. The UI talks to it only through messages.

use crate::compositor::{Canvas, Pipeline, Quad};
use crate::display::DisplayCapture;
use crate::gpu::{Gpu, Texture};
use crate::preview::Presenter;
use crate::{image, RenderError, Result};
use crest_core::layout::{render_list, Affine, Draw};
use crest_core::profile::FrameRate;
use crest_core::{ItemId, SceneCollection, SceneId, SourceId, SourceKind};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{channel, sync_channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Live numbers for the status bar / performance dashboard.
#[derive(Default)]
pub struct Stats {
    /// Frames per second × 100.
    pub fps_x100: AtomicU32,
    /// Average CPU time to build one frame (µs), over the last second.
    pub frame_us: AtomicU32,
    pub adapter: Mutex<String>,
    pub software: AtomicBool,
    errors: Mutex<Vec<String>>,
    sizes: Mutex<HashMap<SourceId, (u32, u32)>>,
}

impl Stats {
    /// Source errors reported since the last call.
    pub fn take_errors(&self) -> Vec<String> {
        std::mem::take(&mut *self.errors.lock().unwrap())
    }

    /// Pixel size of every source that currently delivers a picture — for
    /// "fit to canvas" and for hit-testing clicks in the preview.
    pub fn source_sizes(&self) -> HashMap<SourceId, (u32, u32)> {
        self.sizes.lock().unwrap().clone()
    }

    fn push_error(&self, msg: String) {
        self.errors.lock().unwrap().push(msg);
    }
}

enum Cmd {
    Scene(Arc<SceneCollection>, SceneId),
    Canvas(u32, u32, FrameRate),
    Preview(Option<(isize, u32, u32)>),
    Selection(Option<ItemId>),
    Stop,
}

pub struct Engine {
    tx: Sender<Cmd>,
    pub stats: Arc<Stats>,
    thread: Option<JoinHandle<()>>,
}

impl Engine {
    /// Starts the render thread. Fails if no Direct3D 11 device can be made.
    pub fn start(width: u32, height: u32, fps: FrameRate) -> Result<Engine> {
        let (tx, rx) = channel();
        let (ready_tx, ready_rx) = sync_channel(1);
        let stats = Arc::new(Stats::default());
        let st = stats.clone();
        let thread = std::thread::Builder::new()
            .name("crest-render".into())
            .spawn(move || {
                let setup = (|| -> Result<Worker> {
                    let gpu = Gpu::new(false)?;
                    let pipeline = Pipeline::new(&gpu)?;
                    let canvas = Canvas::new(&gpu, width, height)?;
                    Worker::new(gpu, pipeline, canvas, fps, st.clone())
                })();
                match setup {
                    Ok(worker) => {
                        *st.adapter.lock().unwrap() = worker.gpu.adapter_name.clone();
                        st.software.store(worker.gpu.software, Ordering::Relaxed);
                        let _ = ready_tx.send(Ok(()));
                        image::init_com();
                        worker.run(rx);
                    }
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                    }
                }
            })
            .map_err(|e| RenderError::Os(e.to_string()))?;
        match ready_rx.recv() {
            Ok(Ok(())) => Ok(Engine {
                tx,
                stats,
                thread: Some(thread),
            }),
            Ok(Err(e)) => {
                let _ = thread.join();
                Err(e)
            }
            Err(_) => Err(RenderError::Os("render thread ended during start".into())),
        }
    }

    pub fn set_scene(&self, coll: Arc<SceneCollection>, scene: SceneId) {
        let _ = self.tx.send(Cmd::Scene(coll, scene));
    }

    pub fn set_canvas(&self, width: u32, height: u32, fps: FrameRate) {
        let _ = self.tx.send(Cmd::Canvas(width, height, fps));
    }

    /// Where to show the preview: child-window handle and its size in
    /// pixels, or `None` to stop presenting.
    pub fn set_preview(&self, target: Option<(isize, u32, u32)>) {
        let _ = self.tx.send(Cmd::Preview(target));
    }

    /// Item to outline in the preview (never drawn into the output).
    pub fn set_selection(&self, item: Option<ItemId>) {
        let _ = self.tx.send(Cmd::Selection(item));
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.tx.send(Cmd::Stop);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

// ------------------------------------------------------------------ worker

enum State {
    Image(Texture),
    Display(DisplayCapture),
    Window(crate::window_capture::WindowCapture),
    /// Kind not rendered yet (window/game/webcam/video/text — later stages)
    /// or has no picture (audio).
    NoVideo,
    Failed {
        since: Instant,
    },
}

struct Instance {
    kind: SourceKind,
    state: State,
    last_used: Instant,
}

impl Instance {
    fn size(&self) -> Option<(u32, u32)> {
        self.texture().map(|(t, _)| (t.width, t.height))
    }
    fn texture(&self) -> Option<(&Texture, bool)> {
        match &self.state {
            State::Image(t) => Some((t, false)),
            State::Display(d) => d.texture().map(|t| (t, true)),
            State::Window(w) => w.texture().map(|t| (t, true)),
            _ => None,
        }
    }
    fn cursor(&self) -> Option<crate::display::CursorView<'_>> {
        match &self.state {
            State::Display(d) => d.cursor(),
            _ => None,
        }
    }
}

const RETRY_AFTER: Duration = Duration::from_secs(3);
const KEEP_UNUSED: Duration = Duration::from_secs(5);

/// Selection outline: four thin quads along the item's edges, in preview
/// window pixels (`sx`, `sy` = window size / canvas size).
fn outline(d: &Draw, sx: f32, sy: f32, thickness: f32) -> [Affine; 4] {
    let p = |u: f32, v: f32| {
        let (x, y) = d.matrix.apply(u, v);
        (x * sx, y * sy)
    };
    let c = [p(0.0, 0.0), p(1.0, 0.0), p(1.0, 1.0), p(0.0, 1.0)];
    let edge = |a: (f32, f32), b: (f32, f32)| {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len = (dx * dx + dy * dy).sqrt().max(1e-3);
        let (nx, ny) = (-dy / len * thickness, dx / len * thickness);
        Affine {
            a: dx,
            b: dy,
            c: nx,
            d: ny,
            tx: a.0 - nx / 2.0,
            ty: a.1 - ny / 2.0,
        }
    };
    [
        edge(c[0], c[1]),
        edge(c[1], c[2]),
        edge(c[2], c[3]),
        edge(c[3], c[0]),
    ]
}

/// Quad for the mouse cursor of a display capture, inside the item's quad.
/// `None` if the cursor lies outside the (cropped) picture.
fn cursor_matrix(
    d: &Draw,
    frame: (u32, u32),
    cursor: (i32, i32),
    cursor_size: (u32, u32),
) -> Option<Affine> {
    let (fw, fh) = (frame.0 as f32, frame.1 as f32);
    let (du, dv) = (d.uv[2] - d.uv[0], d.uv[3] - d.uv[1]);
    if du <= 0.0 || dv <= 0.0 || fw <= 0.0 || fh <= 0.0 {
        return None;
    }
    let u = (cursor.0 as f32 / fw - d.uv[0]) / du;
    let v = (cursor.1 as f32 / fh - d.uv[1]) / dv;
    let su = cursor_size.0 as f32 / fw / du;
    let sv = cursor_size.1 as f32 / fh / dv;
    if u >= 1.0 || v >= 1.0 || u + su <= 0.0 || v + sv <= 0.0 {
        return None;
    }
    Some(d.matrix.then_after(&Affine {
        a: su,
        b: 0.0,
        c: 0.0,
        d: sv,
        tx: u,
        ty: v,
    }))
}

/// Finds the saved window among the running ones and starts capturing it.
fn open_window(
    gpu: &Gpu,
    target: &crest_core::source::WindowMatch,
    with_cursor: bool,
) -> Result<crate::window_capture::WindowCapture> {
    if target.executable.is_empty() && target.title.is_none() {
        return Err(RenderError::Source("kein Fenster ausgewählt".into()));
    }
    let found = crest_platform::window_list::find(
        &target.executable,
        target.class.as_deref(),
        target.title.as_deref(),
    )
    .ok_or_else(|| {
        let what = target
            .title
            .clone()
            .unwrap_or_else(|| target.executable.clone());
        RenderError::Source(format!(
            "„{what}“ ist nicht geöffnet – Crest verbindet sich, sobald es läuft"
        ))
    })?;
    crate::window_capture::WindowCapture::new(gpu, found.hwnd, with_cursor)
}

struct Worker {
    gpu: Gpu,
    pipeline: Pipeline,
    canvas: Canvas,
    fps: FrameRate,
    stats: Arc<Stats>,
    scene: Option<(Arc<SceneCollection>, SceneId)>,
    sources: HashMap<SourceId, Instance>,
    presenter: Option<(isize, Presenter)>,
    last_error: HashMap<SourceId, String>,
    selection: Option<ItemId>,
    draws: Vec<Draw>,
    /// 1×1 texture in the accent colour, for the selection outline.
    accent: Texture,
}

impl Worker {
    fn new(
        gpu: Gpu,
        pipeline: Pipeline,
        canvas: Canvas,
        fps: FrameRate,
        stats: Arc<Stats>,
    ) -> Result<Self> {
        // Theme.moon #F2C14E as BGRA.
        let accent = gpu.texture(1, 1, false, Some(&[0x4E, 0xC1, 0xF2, 0xFF]))?;
        Ok(Worker {
            gpu,
            pipeline,
            canvas,
            fps,
            stats,
            scene: None,
            sources: HashMap::new(),
            presenter: None,
            last_error: HashMap::new(),
            selection: None,
            draws: Vec::new(),
            accent,
        })
    }

    fn report(&mut self, id: SourceId, name: &str, err: &RenderError) {
        let msg = format!("{name}: {err}");
        if self.last_error.get(&id) != Some(&msg) {
            self.last_error.insert(id, msg.clone());
            self.stats.push_error(msg);
        }
    }

    fn open(&self, kind: &SourceKind) -> Result<State> {
        Ok(match kind {
            SourceKind::Image { path } => State::Image(image::load_texture(&self.gpu, path)?),
            SourceKind::Display {
                monitor,
                capture_cursor,
            } => State::Display(DisplayCapture::new(
                &self.gpu,
                monitor.as_deref(),
                *capture_cursor,
            )?),
            SourceKind::Window {
                target,
                capture_cursor,
            } => State::Window(open_window(&self.gpu, target, *capture_cursor)?),
            // Game capture starts as capture of the game's window.
            SourceKind::Game { target } => State::Window(open_window(&self.gpu, target, false)?),
            _ => State::NoVideo,
        })
    }

    /// Opens, refreshes and retries the sources the active scene shows.
    fn update_sources(&mut self) {
        let Some((coll, scene)) = self.scene.clone() else {
            return;
        };
        let mut ids = Vec::new();
        let _ = coll.visit_visible(scene, |item, _| {
            if let Some(s) = item.source() {
                ids.push(s);
            }
        });
        let now = Instant::now();
        for id in ids {
            let Ok(src) = coll.source(id) else { continue };
            let stale = self
                .sources
                .get(&id)
                .map(|i| i.kind != src.kind)
                .unwrap_or(true);
            let retry = matches!(
                self.sources.get(&id),
                Some(Instance { state: State::Failed { since }, .. }) if now.duration_since(*since) > RETRY_AFTER
            );
            if stale || retry {
                // Release the old capture before opening a new one on the same monitor.
                self.sources.remove(&id);
                let state = match self.open(&src.kind) {
                    Ok(s) => {
                        self.last_error.remove(&id);
                        s
                    }
                    Err(e) => {
                        self.report(id, &src.name, &e);
                        State::Failed { since: now }
                    }
                };
                self.sources.insert(
                    id,
                    Instance {
                        kind: src.kind.clone(),
                        state,
                        last_used: now,
                    },
                );
            }
            let inst = self.sources.get_mut(&id).unwrap();
            inst.last_used = now;
            let updated = match &mut inst.state {
                State::Display(d) => d.update(&self.gpu),
                State::Window(w) => w.update(&self.gpu),
                _ => Ok(()),
            };
            if let Err(e) = updated {
                inst.state = State::Failed { since: now };
                self.report(id, &src.name, &e);
            }
        }
        // Free GPU memory and stop captures nothing shows anymore.
        self.sources
            .retain(|_, i| now.duration_since(i.last_used) < KEEP_UNUSED);
        let sizes: HashMap<SourceId, (u32, u32)> = self
            .sources
            .iter()
            .filter_map(|(id, i)| i.size().map(|s| (*id, s)))
            .collect();
        *self.stats.sizes.lock().unwrap() = sizes;
    }

    fn compose(&mut self) -> Result<()> {
        let (w, h) = self.canvas.size();
        self.pipeline
            .begin(&self.gpu, self.canvas.rtv(), w, h, [0.0, 0.0, 0.0, 1.0]);
        let Some((coll, scene)) = self.scene.clone() else {
            self.draws.clear();
            return Ok(());
        };
        let sources = &self.sources;
        let draws = render_list(&coll, scene, |id| sources.get(&id).and_then(|i| i.size()))
            .map_err(|e| RenderError::Os(e.to_string()))?;
        for d in &draws {
            let Some(inst) = self.sources.get(&d.source) else {
                continue;
            };
            let Some((tex, opaque)) = inst.texture() else {
                continue;
            };
            self.pipeline.draw(
                &self.gpu,
                w,
                h,
                &Quad {
                    srv: &tex.srv,
                    matrix: d.matrix,
                    uv: d.uv,
                    opacity: 1.0,
                    opaque,
                },
            )?;
            if let Some(cur) = inst.cursor() {
                let size = (cur.texture.width, cur.texture.height);
                if let Some(m) = cursor_matrix(d, (tex.width, tex.height), (cur.x, cur.y), size) {
                    self.pipeline.draw(
                        &self.gpu,
                        w,
                        h,
                        &Quad {
                            srv: &cur.texture.srv,
                            matrix: m,
                            uv: [0.0, 0.0, 1.0, 1.0],
                            opacity: 1.0,
                            opaque: false,
                        },
                    )?;
                }
            }
        }
        self.draws = draws;
        Ok(())
    }

    fn present(&mut self) {
        let Some((_, p)) = &mut self.presenter else {
            return;
        };
        let (cw, ch) = self.canvas.size();
        let (sx, sy) = (p.width as f32 / cw as f32, p.height as f32 / ch as f32);
        let overlay: Vec<Affine> = self
            .selection
            .and_then(|sel| self.draws.iter().find(|d| d.item == sel))
            .map(|d| outline(d, sx, sy, 2.0).to_vec())
            .unwrap_or_default();
        if let Err(e) = p.present(
            &self.gpu,
            &self.pipeline,
            &self.canvas.target,
            &overlay,
            &self.accent.srv,
        ) {
            self.stats.push_error(format!("Vorschau: {e}"));
            self.presenter = None;
        }
    }

    fn handle(&mut self, cmd: Cmd) -> bool {
        match cmd {
            Cmd::Stop => return false,
            Cmd::Scene(c, s) => self.scene = Some((c, s)),
            Cmd::Selection(item) => self.selection = item,
            Cmd::Canvas(w, h, fps) => {
                self.fps = fps;
                if self.canvas.size() != (w, h) {
                    match Canvas::new(&self.gpu, w, h) {
                        Ok(c) => self.canvas = c,
                        Err(e) => self.stats.push_error(format!("Leinwand {w}×{h}: {e}")),
                    }
                }
            }
            Cmd::Preview(None) => self.presenter = None,
            Cmd::Preview(Some((hwnd, w, h))) => {
                let same_window = matches!(&self.presenter, Some((hw, _)) if *hw == hwnd);
                if same_window {
                    if let Some((_, p)) = &mut self.presenter {
                        if let Err(e) = p.resize(&self.gpu, w, h) {
                            self.stats.push_error(format!("Vorschau: {e}"));
                        }
                    }
                } else {
                    self.presenter = None; // release the old swap chain first
                    match Presenter::new(&self.gpu, hwnd, w, h) {
                        Ok(p) => self.presenter = Some((hwnd, p)),
                        Err(e) => self.stats.push_error(format!("Vorschau: {e}")),
                    }
                }
            }
        }
        true
    }

    fn run(mut self, rx: Receiver<Cmd>) {
        let mut next = Instant::now();
        let mut window_start = Instant::now();
        let mut frames = 0u32;
        let mut busy = Duration::ZERO;
        loop {
            while let Ok(cmd) = rx.try_recv() {
                if !self.handle(cmd) {
                    return;
                }
            }
            let t0 = Instant::now();
            self.update_sources();
            if let Err(e) = self.compose() {
                self.stats.push_error(format!("Rendern: {e}"));
            }
            self.present();
            busy += t0.elapsed();
            frames += 1;

            let elapsed = window_start.elapsed();
            if elapsed >= Duration::from_secs(1) {
                let fps = frames as f64 / elapsed.as_secs_f64();
                self.stats
                    .fps_x100
                    .store((fps * 100.0) as u32, Ordering::Relaxed);
                self.stats.frame_us.store(
                    (busy.as_micros() / frames.max(1) as u128) as u32,
                    Ordering::Relaxed,
                );
                frames = 0;
                busy = Duration::ZERO;
                window_start = Instant::now();
            }

            // Pace to the canvas frame rate. std's sleep uses a
            // high-resolution waitable timer on Windows 10 1803+.
            let interval = Duration::from_nanos(self.fps.interval_ns());
            next += interval;
            let now = Instant::now();
            if next > now {
                // Wake for commands quickly even at low frame rates.
                match rx.recv_timeout(next - now) {
                    Ok(cmd) => {
                        if !self.handle(cmd) {
                            return;
                        }
                        let now = Instant::now();
                        if next > now {
                            std::thread::sleep(next - now);
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            } else if now - next > interval {
                next = now; // fell behind; don't try to catch up with a burst
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draw(matrix: Affine, uv: [f32; 4]) -> Draw {
        Draw {
            item: ItemId(1),
            source: SourceId(1),
            parent: Affine::IDENTITY,
            matrix,
            uv,
        }
    }

    #[test]
    fn outline_follows_edges() {
        let d = draw(
            Affine {
                a: 100.0,
                b: 0.0,
                c: 0.0,
                d: 50.0,
                tx: 10.0,
                ty: 20.0,
            },
            [0.0, 0.0, 1.0, 1.0],
        );
        let q = outline(&d, 0.5, 0.5, 2.0);
        // Top edge: starts at (5, 10), runs 50 px right, 2 px thick, centred on the edge.
        assert_eq!(q[0].apply(0.0, 0.0), (5.0, 9.0));
        assert_eq!(q[0].apply(1.0, 1.0), (55.0, 11.0));
    }

    #[test]
    fn cursor_lands_on_the_right_pixel() {
        // 1920×1080 frame shown 1:1 at the canvas origin.
        let d = draw(Affine::scale(1920.0, 1080.0), [0.0, 0.0, 1.0, 1.0]);
        let m = cursor_matrix(&d, (1920, 1080), (100, 200), (32, 32)).unwrap();
        assert_eq!(m.apply(0.0, 0.0), (100.0, 200.0));
        assert_eq!(m.apply(1.0, 1.0), (132.0, 232.0));
    }

    #[test]
    fn cursor_respects_crop() {
        // Left half cropped away: the frame's x = 960 is the item's left edge.
        let d = draw(Affine::scale(960.0, 1080.0), [0.5, 0.0, 1.0, 1.0]);
        let m = cursor_matrix(&d, (1920, 1080), (1000, 0), (32, 32)).unwrap();
        let (x, y) = m.apply(0.0, 0.0);
        assert!((x - 40.0).abs() < 1e-3 && y.abs() < 1e-3, "({x}, {y})");
        assert!(cursor_matrix(&d, (1920, 1080), (100, 0), (32, 32)).is_none());
    }

    #[test]
    fn stats_errors_are_taken_once() {
        let s = Stats::default();
        s.push_error("x".into());
        assert_eq!(s.take_errors(), vec!["x".to_string()]);
        assert!(s.take_errors().is_empty());
    }
}
