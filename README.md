# Crest Studios

A streaming and recording app for Windows: lightweight, fast, and built with
its own anime-inspired design language. A **Mooncrest Group** project.

> **Status: early development.** The app starts, manages scenes and sources,
> and shows a live GPU-rendered preview (display capture and images).
> Recording and streaming are next. Progress: [`docs/ROADMAP.md`](docs/ROADMAP.md).

## Try it

Every push automatically builds a Windows version. On GitHub, go to
**Actions → latest "CI" run → Artifacts → `crest-studios-windows-x64`**,
download it, unzip it and run `crest-studios.exe`.

Windows may show "Windows protected your PC" because the build is not signed
yet. Click "More info" → "Run anyway".

## Goals

- Low RAM and CPU use; the image stays on the GPU from capture to encoder
- Hardware encoding: NVIDIA NVENC, AMD AMF, Intel Quick Sync, plus x264
- Crash-safe recordings (MKV / fragmented MP4)
- Streaming over RTMP, RTMPS and SRT with automatic reconnect
- An original design instead of an OBS copy (see [`docs/DESIGN-SYSTEM.md`](docs/DESIGN-SYSTEM.md))

Performance claims are only made once they have been measured.

## Project layout

```
crates/
  crest-core      Scenes, sources, profiles, layout math, crash-safe saving
  crest-audio     Audio filters (gain, meter, noise gate, compressor)
  crest-render    Direct3D 11 compositor, live preview, display capture, images
  crest-platform  Windows: Credential Manager, GPU/monitor detection, RAM usage
  crest-app       The desktop app (Slint UI)
docs/
  ARCHITECTURE.md  Technical decisions and the reasons behind them
  DESIGN-SYSTEM.md Colours, typography, spacing, components
  ROADMAP.md       Development progress
```

The documents in `docs/` are currently written in German.

## Building

Requirements: Windows 10/11 and [Rust](https://rustup.rs) (stable).

```powershell
cargo run --release -p crest-app                           # start the app
cargo test --workspace                                     # run all tests
cargo run -p crest-platform --example sysinfo              # list GPUs and monitors
cargo run --release -p crest-audio --example dsp_bench     # measure audio CPU load
```

The platform-independent parts (`crest-core`, `crest-audio`) also build and
test on Linux and macOS.

## License

Not decided yet.
