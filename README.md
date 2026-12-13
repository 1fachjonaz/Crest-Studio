# Crest Studios

Streaming- und Aufnahme-App für Windows – leicht, schnell, mit eigener
Anime-Designsprache. Ein Projekt der **Mooncrest Group**.

> **Status: frühe Entwicklung.** Die App startet und verwaltet Szenen und
> Quellen; Bild, Aufnahme und Streaming folgen. Stand: [`docs/ROADMAP.md`](docs/ROADMAP.md).

## Ausprobieren

Jeder Push baut automatisch eine Windows-Version: Auf GitHub unter
**Actions → neuester „CI“-Lauf → Artifacts → `crest-studios-windows-x64`**
herunterladen, entpacken, `crest-studios.exe` starten.

## Ziele

- Wenig RAM und CPU, Bild bleibt von der Aufnahme bis zum Encoder auf der GPU
- Hardware-Encoding: NVIDIA NVENC, AMD AMF, Intel Quick Sync, dazu x264
- Absturzsichere Aufnahmen (MKV / fragmentiertes MP4)
- Streaming über RTMP, RTMPS und SRT mit automatischem Reconnect
- Eigenes Design statt OBS-Kopie – siehe [`docs/DESIGN-SYSTEM.md`](docs/DESIGN-SYSTEM.md)

Leistungsaussagen gibt es erst, wenn sie gemessen sind.

## Aufbau

```
crates/
  crest-core      Szenen, Quellen, Profile, absturzsicheres Speichern
  crest-audio     Audio-Filter (Gain, Pegel, Noise Gate, Kompressor)
  crest-platform  Windows: Credential Manager, GPU-/Monitor-Erkennung, RAM
  crest-app       Die Desktop-App (Slint-Oberfläche)
docs/
  ARCHITECTURE.md Technik-Entscheidungen und Begründungen
  DESIGN-SYSTEM.md Farben, Schrift, Abstände, Komponenten
  ROADMAP.md      Stand der Entwicklung
```

## Bauen

Voraussetzungen: Windows 10/11, [Rust](https://rustup.rs) (stable).

```powershell
cargo run --release -p crest-app                           # App starten
cargo test --workspace                                     # alle Tests
cargo run -p crest-platform --example sysinfo              # zeigt GPU + Monitore
cargo run --release -p crest-audio --example dsp_bench     # misst Audio-CPU-Last
```

Die plattformunabhängigen Teile (`crest-core`, `crest-audio`) bauen und testen
auch unter Linux und macOS.

## Lizenz

Noch nicht festgelegt.
