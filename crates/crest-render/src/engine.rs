//! The render thread: keeps capture sources alive, composes the active
//! scene into the canvas at the configured frame rate and presents it to the
//! preview. The UI talks to it only through messages.

use crate::compositor::{Canvas, Pipeline, Quad};
use crate::display::DisplayCapture;
use crate::gpu::{Gpu, Texture};
use crate::preview::Presenter;
use crate::{image, RenderError, Result};
use crest_core::layout::render_list;
use crest_core::profile::FrameRate;
use crest_core::{SceneCollection, SceneId, SourceId, SourceKind};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{channel, sync_channel, Receiver, Sender};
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
    pub software: std::sync::atomic::AtomicBool,
    errors: Mutex<Vec<String>>,
}

impl Stats {
    /// Source errors reported since the last call.
    pub fn take_errors(&self) -> Vec<String> {
        std::mem::take(&mut *self.errors.lock().unwrap())
    }
}

enum Cmd {
    Scene(Arc<SceneCollection>, SceneId),
    Canvas(u32, u32, FrameRate),
    Preview(Option<(isize, u32, u32)>),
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
                let setup = (|| -> Result<(Gpu, Pipeline, Canvas)> {
                    let gpu = Gpu::new(false)?;
                    let pipeline = Pipeline::new(&gpu)?;
                    let canvas = Canvas::new(&gpu, width, height)?;
                    Ok((gpu, pipeline, canvas))
                })();
                match setup {
                    Ok((gpu, pipeline, canvas)) => {
                        *st.adapter.lock().unwrap() = gpu.adapter_name.clone();
                        st.software.store(gpu.software, Ordering::Relaxed);
                        let _ = ready_tx.send(Ok(()));
                        image::init_com();
                        Worker::new(gpu, pipeline, canvas, fps, st).run(rx);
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
        match &self.state {
            State::Image(t) => Some((t.width, t.height)),
            State::Display(d) => d.texture().map(|t| (t.width, t.height)),
            _ => None,
        }
    }
    fn texture(&self) -> Option<(&Texture, bool)> {
        match &self.state {
            State::Image(t) => Some((t, false)),
            State::Display(d) => d.texture().map(|t| (t, true)),
            _ => None,
        }
    }
}

const RETRY_AFTER: Duration = Duration::from_secs(3);
const KEEP_UNUSED: Duration = Duration::from_secs(5);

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
}

impl Worker {
    fn new(
        gpu: Gpu,
        pipeline: Pipeline,
        canvas: Canvas,
        fps: FrameRate,
        stats: Arc<Stats>,
    ) -> Self {
        Worker {
            gpu,
            pipeline,
            canvas,
            fps,
            stats,
            scene: None,
            sources: HashMap::new(),
            presenter: None,
            last_error: HashMap::new(),
        }
    }

    fn report(&mut self, id: SourceId, name: &str, err: &RenderError) {
        let msg = format!("{name}: {err}");
        if self.last_error.get(&id) != Some(&msg) {
            self.last_error.insert(id, msg.clone());
            self.stats.errors.lock().unwrap().push(msg);
        }
    }

    fn open(&self, kind: &SourceKind) -> Result<State> {
        Ok(match kind {
            SourceKind::Image { path } => State::Image(image::load_texture(&self.gpu, path)?),
            SourceKind::Display { monitor, .. } => {
                State::Display(DisplayCapture::new(&self.gpu, monitor.as_deref())?)
            }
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
            let retry = matches!(self.sources.get(&id), Some(Instance { state: State::Failed { since }, .. }) if now.duration_since(*since) > RETRY_AFTER);
            if stale || retry {
                let state = match self.open(&src.kind) {
                    Ok(s) => {
                        self.last_error.remove(&id);
                        s
                    }
                    Err(e) => {
                        let name = src.name.clone();
                        self.report(id, &name, &e);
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
            if let State::Display(d) = &mut inst.state {
                if let Err(e) = d.update(&self.gpu) {
                    inst.state = State::Failed { since: now };
                    let name = src.name.clone();
                    self.report(id, &name, &e);
                }
            }
        }
        // Free GPU memory and stop captures nothing shows anymore.
        self.sources
            .retain(|_, i| now.duration_since(i.last_used) < KEEP_UNUSED);
    }

    fn compose(&mut self) -> Result<()> {
        let (w, h) = self.canvas.size();
        self.pipeline
            .begin(&self.gpu, self.canvas.rtv(), w, h, [0.0, 0.0, 0.0, 1.0]);
        let Some((coll, scene)) = self.scene.clone() else {
            return Ok(());
        };
        let sources = &self.sources;
        let draws = render_list(&coll, scene, |id| sources.get(&id).and_then(|i| i.size()))
            .map_err(|e| RenderError::Os(e.to_string()))?;
        for d in draws {
            if let Some((tex, opaque)) = self.sources.get(&d.source).and_then(|i| i.texture()) {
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
            }
        }
        Ok(())
    }

    fn handle(&mut self, cmd: Cmd) -> bool {
        match cmd {
            Cmd::Stop => return false,
            Cmd::Scene(c, s) => self.scene = Some((c, s)),
            Cmd::Canvas(w, h, fps) => {
                self.fps = fps;
                if self.canvas.size() != (w, h) {
                    match Canvas::new(&self.gpu, w, h) {
                        Ok(c) => self.canvas = c,
                        Err(e) => self
                            .stats
                            .errors
                            .lock()
                            .unwrap()
                            .push(format!("Leinwand {w}×{h}: {e}")),
                    }
                }
            }
            Cmd::Preview(None) => self.presenter = None,
            Cmd::Preview(Some((hwnd, w, h))) => {
                let same_window = matches!(&self.presenter, Some((hw, _)) if *hw == hwnd);
                if same_window {
                    if let Some((_, p)) = &mut self.presenter {
                        if let Err(e) = p.resize(&self.gpu, w, h) {
                            self.stats
                                .errors
                                .lock()
                                .unwrap()
                                .push(format!("Vorschau: {e}"));
                        }
                    }
                } else {
                    self.presenter = None; // release the old swap chain first
                    match Presenter::new(&self.gpu, hwnd, w, h) {
                        Ok(p) => self.presenter = Some((hwnd, p)),
                        Err(e) => self
                            .stats
                            .errors
                            .lock()
                            .unwrap()
                            .push(format!("Vorschau: {e}")),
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
                self.stats
                    .errors
                    .lock()
                    .unwrap()
                    .push(format!("Rendern: {e}"));
            }
            if let Some((_, p)) = &mut self.presenter {
                if let Err(e) = p.present(&self.gpu, &self.pipeline, &self.canvas.target) {
                    self.stats
                        .errors
                        .lock()
                        .unwrap()
                        .push(format!("Vorschau: {e}"));
                    self.presenter = None;
                }
            }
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
            next += Duration::from_nanos(self.fps.interval_ns());
            let now = Instant::now();
            if next > now {
                // Wake for commands quickly even at low frame rates.
                match rx.recv_timeout(next - now) {
                    Ok(cmd) => {
                        if !self.handle(cmd) {
                            return;
                        }
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
                }
                // A command arrived early: sleep the rest of the frame.
                let now = Instant::now();
                if next > now {
                    std::thread::sleep(next - now);
                }
            } else if now - next > Duration::from_nanos(self.fps.interval_ns()) {
                next = now; // fell behind; don't try to catch up with a burst
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn stats_errors_are_taken_once() {
        let s = super::Stats::default();
        s.errors.lock().unwrap().push("x".into());
        assert_eq!(s.take_errors(), vec!["x".to_string()]);
        assert!(s.take_errors().is_empty());
    }
}
