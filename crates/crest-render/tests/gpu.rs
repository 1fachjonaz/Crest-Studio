//! Real Direct3D 11 tests. They run on Windows (CI uses the WARP software
//! rasteriser, so results are exact and need no graphics card).
#![cfg(windows)]

use crest_core::layout::{crop_uv, draw_for, Affine};
use crest_core::profile::FrameRate;
use crest_core::source::SourceKind;
use crest_core::transform::{Crop, Transform};
use crest_core::SceneCollection;
use crest_render::compositor::{Canvas, Pipeline, Quad};
use crest_render::engine::Engine;
use crest_render::gpu::{Gpu, Texture};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::Duration;

const RED: [u8; 4] = [0, 0, 255, 255]; // BGRA
const BLUE: [u8; 4] = [255, 0, 0, 255];
const BLACK: [u8; 4] = [0, 0, 0, 255];

fn setup(w: u32, h: u32) -> (Gpu, Pipeline, Canvas) {
    let gpu = Gpu::new(true).expect("WARP device");
    let p = Pipeline::new(&gpu).expect("shaders compile");
    let c = Canvas::new(&gpu, w, h).unwrap();
    (gpu, p, c)
}

fn solid(gpu: &Gpu, w: u32, h: u32, px: &[[u8; 4]]) -> Texture {
    let data: Vec<u8> = px.iter().flatten().copied().collect();
    gpu.texture(w, h, false, Some(&data)).unwrap()
}

fn pixel(img: &(u32, u32, Vec<u8>), x: u32, y: u32) -> [u8; 4] {
    let i = ((y * img.0 + x) * 4) as usize;
    img.2[i..i + 4].try_into().unwrap()
}

fn render(
    gpu: &Gpu,
    p: &Pipeline,
    c: &Canvas,
    tex: &Texture,
    t: &Transform,
) -> (u32, u32, Vec<u8>) {
    let (w, h) = c.size();
    p.begin(gpu, c.rtv(), w, h, [0.0, 0.0, 0.0, 1.0]);
    p.draw(
        gpu,
        w,
        h,
        &Quad {
            srv: &tex.srv,
            matrix: draw_for(t, &[], tex.width, tex.height),
            uv: crop_uv(t, tex.width, tex.height),
            opacity: 1.0,
            opaque: false,
        },
    )
    .unwrap();
    gpu.read_back(&c.target.tex).unwrap()
}

#[test]
fn places_and_scales() {
    let (gpu, p, c) = setup(64, 64);
    let tex = solid(&gpu, 4, 4, &[RED; 16]);
    let t = Transform {
        x: 16.0,
        y: 16.0,
        scale_x: 4.0,
        scale_y: 4.0,
        ..Default::default()
    };
    let img = render(&gpu, &p, &c, &tex, &t);
    assert_eq!(pixel(&img, 20, 20), RED);
    assert_eq!(pixel(&img, 31, 31), RED);
    assert_eq!(pixel(&img, 33, 33), BLACK);
    assert_eq!(pixel(&img, 10, 10), BLACK);
}

#[test]
fn rotates_clockwise_around_centre() {
    let (gpu, p, c) = setup(64, 64);
    // 2×1 texture: left red, right blue; 32×16 on screen, centred at (32, 32).
    let tex = solid(&gpu, 2, 1, &[RED, BLUE]);
    let mut t = Transform {
        x: 16.0,
        y: 24.0,
        scale_x: 16.0,
        scale_y: 16.0,
        ..Default::default()
    };
    t.set_rotation(90.0);
    let img = render(&gpu, &p, &c, &tex, &t);
    // Clockwise: the left (red) half ends up on top.
    assert_eq!(pixel(&img, 32, 20), RED);
    assert_eq!(pixel(&img, 32, 44), BLUE);
    assert_eq!(pixel(&img, 20, 32), BLACK); // outside the turned quad
}

#[test]
fn crops() {
    let (gpu, p, c) = setup(32, 32);
    let tex = solid(&gpu, 2, 1, &[RED, BLUE]);
    let t = Transform {
        scale_x: 16.0,
        scale_y: 16.0,
        crop: Crop {
            left: 1,
            top: 0,
            right: 0,
            bottom: 0,
        },
        ..Default::default()
    };
    let img = render(&gpu, &p, &c, &tex, &t);
    assert_eq!(pixel(&img, 8, 8), BLUE);
    assert_eq!(pixel(&img, 24, 8), BLACK); // cropped item is only 16 px wide
}

#[test]
fn blends_premultiplied_alpha() {
    let (gpu, p, c) = setup(8, 8);
    // 50 % white, premultiplied: (128,128,128,128).
    let tex = solid(&gpu, 1, 1, &[[128, 128, 128, 128]]);
    let t = Transform {
        scale_x: 8.0,
        scale_y: 8.0,
        ..Default::default()
    };
    let px = pixel(&render(&gpu, &p, &c, &tex, &t), 4, 4);
    for ch in &px[..3] {
        assert!((*ch as i32 - 128).abs() <= 1, "{px:?}");
    }
}

#[test]
fn preview_blit_matrix_covers_target() {
    let (gpu, p, c) = setup(16, 16);
    let tex = solid(&gpu, 1, 1, &[BLUE]);
    p.begin(&gpu, c.rtv(), 16, 16, [0.0, 0.0, 0.0, 1.0]);
    p.draw(
        &gpu,
        16,
        16,
        &Quad {
            srv: &tex.srv,
            matrix: Affine::scale(16.0, 16.0),
            uv: [0.0, 0.0, 1.0, 1.0],
            opacity: 1.0,
            opaque: true,
        },
    )
    .unwrap();
    let img = gpu.read_back(&c.target.tex).unwrap();
    assert_eq!(pixel(&img, 0, 0), BLUE);
    assert_eq!(pixel(&img, 15, 15), BLUE);
}

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/quad.png")
}

#[test]
fn decodes_png_premultiplied() {
    let px = crest_render::image::decode(&fixture()).unwrap();
    assert_eq!((px.width, px.height), (2, 2));
    assert_eq!(&px.data[0..4], &RED); // top-left red
    assert_eq!(&px.data[4..8], &[0, 255, 0, 255]); // green
    assert_eq!(&px.data[8..12], &BLUE);
    let w = &px.data[12..16]; // white at alpha 128 → premultiplied ≈ 128
    assert_eq!(w[3], 128);
    assert!((w[0] as i32 - 128).abs() <= 1);
}

#[test]
fn missing_image_gives_readable_error() {
    let err = crest_render::image::decode(std::path::Path::new("C:/does/not/exist.png"))
        .err()
        .unwrap();
    assert!(err.to_string().contains("exist.png"), "{err}");
}

/// Desktop Duplication needs an interactive desktop; CI runners may not
/// have one. Report instead of failing there.
#[test]
fn display_capture_if_available() {
    let gpu = Gpu::new(false).unwrap();
    match crest_render::display::DisplayCapture::new(&gpu, None, true) {
        Ok(mut cap) => {
            for _ in 0..30 {
                cap.update(&gpu).unwrap();
                if cap.texture().is_some() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(33));
            }
            println!(
                "captured {} -> {:?}",
                cap.device_name,
                cap.texture().map(|t| (t.width, t.height))
            );
        }
        Err(e) => println!("display capture not available here: {e}"),
    }
}

#[test]
fn engine_renders_an_image_scene() {
    let mut coll = SceneCollection::new("Test", "S").unwrap();
    let scene = coll.active_scene();
    let src = coll
        .add_source("Bild", SourceKind::Image { path: fixture() })
        .unwrap();
    coll.add_item(scene, src).unwrap();
    let missing = coll
        .add_source(
            "Fehlt",
            SourceKind::Image {
                path: "C:/nope.png".into(),
            },
        )
        .unwrap();
    coll.add_item(scene, missing).unwrap();

    let engine = Engine::start(320, 180, FrameRate::fps(30)).expect("engine starts");
    engine.set_scene(std::sync::Arc::new(coll), scene);
    std::thread::sleep(Duration::from_millis(1500));
    let fps = engine.stats.fps_x100.load(Ordering::Relaxed) as f64 / 100.0;
    println!(
        "engine on {}: {fps:.1} fps, {} µs/frame",
        engine.stats.adapter.lock().unwrap(),
        engine.stats.frame_us.load(Ordering::Relaxed)
    );
    assert!(fps > 20.0, "engine too slow or not running: {fps}");
    let errors = engine.stats.take_errors();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].starts_with("Fehlt:"));
}

/// Opens a real red window and captures it with Windows Graphics Capture.
#[test]
fn window_capture_of_a_real_window() {
    use crest_render::window_capture::WindowCapture;
    use windows::core::w;
    use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::Graphics::Gdi::CreateSolidBrush;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::*;

    if !WindowCapture::is_supported() {
        println!("Windows Graphics Capture not supported here");
        return;
    }
    extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe { DefWindowProcW(h, m, w, l) }
    }
    fn pump() {
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
    unsafe {
        let inst = GetModuleHandleW(None).unwrap();
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: inst.into(),
            lpszClassName: w!("CrestWgcTest"),
            hbrBackground: CreateSolidBrush(COLORREF(0x0000_00FF)), // red (0x00BBGGRR)
            ..Default::default()
        };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("CrestWgcTest"),
            w!("Crest WGC Test"),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            60,
            60,
            320,
            240,
            None,
            None,
            inst,
            None,
        )
        .unwrap();
        for _ in 0..10 {
            pump();
            std::thread::sleep(Duration::from_millis(20));
        }

        let gpu = Gpu::new(false).unwrap();
        let mut cap = WindowCapture::new(&gpu, hwnd.0 as isize, false).expect("capture starts");
        for _ in 0..90 {
            pump();
            cap.update(&gpu).unwrap();
            if cap.texture().is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(33));
        }
        let tex = cap.texture().expect("a frame arrived within 3 s");
        let img = gpu.read_back(&tex.tex).unwrap();
        let centre = pixel(&img, img.0 / 2, img.1 / 2);
        println!(
            "captured window {}×{}, centre pixel {centre:?}",
            img.0, img.1
        );
        assert!(img.0 >= 200 && img.1 >= 150);
        assert_eq!(centre, RED, "client area should be red");

        drop(cap);
        let _ = DestroyWindow(hwnd);
        pump();
    }
}
