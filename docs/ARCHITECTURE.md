# Crest Studios – Architektur

Stand: Stage 1/2 (Dezember 2026). Dieses Dokument hält die technischen
Grundentscheidungen fest und begründet sie. Wenn sich etwas ändert, wird es
hier geändert – nicht nur im Code.

## Ziele in Reihenfolge

1. Wenig RAM, wenig CPU, GPU-Pfad ohne unnötige Kopien
2. Professionelles Streaming und Aufnehmen
3. Eigene Anime-Designsprache (siehe `DESIGN-SYSTEM.md`)
4. Bedienbarkeit
5. Stabilität

Zielplattform: **Windows 10 (1903+) und Windows 11**, x64.
Referenz-Testhardware: GeForce GTX 1070 (NVENC, 6. Gen.).

## Tech-Stack

| Bereich | Entscheidung | Warum |
|---|---|---|
| Sprache | **Rust** | Kein Garbage Collector, keine Laufzeit-Pausen, Speicherfehler werden zur Compile-Zeit verhindert. Gleiche Sprache wie Moon Clips → Code kann geteilt werden. |
| Grafik | **Direct3D 11** (`windows`-Crate) | Windows Graphics Capture und DXGI Desktop Duplication liefern D3D11-Texturen; NVENC, AMF und Quick Sync nehmen D3D11-Texturen direkt an. Damit bleibt das Bild von Capture bis Encoder auf der GPU. D3D12/Vulkan brächte hier keinen messbaren Vorteil, nur mehr Komplexität. |
| Capture | **Windows.Graphics.Capture** (Fenster + Bildschirm), **DXGI Desktop Duplication** als Fallback | Offizielle APIs, kein Code-Injection → keine Probleme mit Anti-Cheat. Hook-basierte Game-Capture (wie OBS) ist ein späteres, optionales Thema. |
| Encoding | **FFmpeg (libavcodec, LGPL, dynamisch gelinkt)** mit D3D11-Hardware-Frames | Ein Pfad für `h264_nvenc`, `hevc_nvenc`, `av1_nvenc`, `h264_amf`, `h264_qsv` und `libx264` (Software). Zero-Copy über `AV_HWDEVICE_TYPE_D3D11VA`. |
| Muxing / Protokolle | **FFmpeg (libavformat)** | MKV, MP4 (fragmentiert), MOV, FLV; RTMP/RTMPS und SRT für Streaming. |
| Audio-Eingang | **WASAPI** (Shared Mode, ereignisgesteuert; Loopback für Desktop-Audio) | Niedrigste Latenz ohne Treiber-Sonderwege. |
| Audio-DSP | **Eigene Filter** (`crest-audio`), Rauschunterdrückung über **RNNoise** (`nnnoiseless`, reines Rust) | Allokationsfrei im Audio-Thread, messbar, keine schwere Abhängigkeit. |
| Oberfläche | **Slint** (nativ, GPU-gerendert) | Deutlich weniger RAM als WebView2/Tauri oder Electron, deklarative `.slint`-Dateien passen perfekt zu einem Design-System mit Tokens. |
| Vorschau | **Eigene DXGI-Swapchain** in einem Kindfenster über dem Vorschau-Bereich | Die Vorschau zeigt direkt die Compositor-Textur der GPU – kein Zurückkopieren in den RAM, kein Umweg über das UI-Framework. |
| Zugangsdaten | **Windows Credential Manager** (`CredWriteW`, DPAPI-geschützt) | Stream-Keys landen nie in JSON-Dateien. |
| Speicherung | JSON mit Schema-Version, **atomar** (Temp-Datei → `fsync` → Umbenennen) plus `.bak` | Ein Absturz beim Speichern kann keine Szenensammlung zerstören. |

Abhängigkeiten werden bewusst klein gehalten. Jede neue Crate braucht einen
Grund, der hier oder im PR steht.

## Datenfluss (Video)

```
 Capture (WGC / DXGI)          Bilder, Videos, Text
        │ ID3D11Texture2D               │
        ▼                               ▼
 ┌──────────────────────────────────────────────┐
 │ Compositor (Grafik-Thread, Takt = Output-FPS) │  ← Szenen-Modell (crest-core)
 │ zeichnet alle sichtbaren Items einer Szene    │
 │ in eine Render-Textur (Basis-Auflösung)       │
 └──────────────┬───────────────────┬───────────┘
                │                   │
        Skalierung + NV12     Vorschau-Swapchain
        (Pixel-Shader, GPU)   (gleiche Textur)
                │
     ┌──────────┴──────────┐
     ▼                     ▼
 Encoder Stream        Encoder Aufnahme   (teilen sich einen Encoder,
 (NVENC/AMF/QSV/x264)                      wenn die Einstellungen gleich sind)
     │                     │
  RTMP/SRT            MKV / fMP4 → Remux zu MP4
```

Die Farbkonvertierung RGBA → NV12 passiert im Shader. Nur bei Software-Encoding
(x264) wird ein Frame in den RAM gelesen – über einen Ring aus Staging-Texturen,
damit die GPU nie auf die CPU wartet.

### Umsetzung der Vorschau (Stage 4)

- Die Layout-Mathematik (`crest-core::layout`) ist plattformunabhängig und
  getestet: Jedes Item wird zu einer 2D-Matrix + Textur-Rechteck.
- Der Render-Thread (`crest-render::engine`) bekommt bei jeder Änderung eine
  Kopie der Szenensammlung, öffnet nur Quellen, die die aktive Szene zeigt,
  und gibt unbenutzte nach 5 s wieder frei (spart GPU-Speicher, stoppt
  Aufnahmen). Fehlgeschlagene Quellen werden alle 3 s neu versucht.
- Ein Shader zeichnet alle Quads; Vertices entstehen aus `SV_VertexID`,
  es gibt keine Vertex-Buffer. Shader werden beim Start mit `D3DCompile`
  übersetzt (`d3dcompiler_47.dll` gehört zu Windows 10/11).
- Das Vorschaufenster ist ein Kindfenster über der Leinwand (UI-Thread
  besitzt es, der Render-Thread präsentiert). Es lässt Mausklicks zur App
  durch. Dialoge, die darüber liegen müssten, blenden es kurz aus; Meldungen
  erscheinen deshalb unten links.

## Datenfluss (Audio)

```
WASAPI Mic ─┐                          ┌─► Spur 1 (Stream-Mix)
WASAPI Loop ├─► Resampler 48 kHz f32 ─► Filterkette pro Quelle ─► Mixer ├─► Spur 2..6 (Aufnahme)
Medien ─────┘   (Ringpuffer, lock-free)  (Gate, RNNoise, Kompressor…)    └─► Monitoring
```

Internes Format: 48 kHz, 32-bit float, interleaved. Blockgröße 480 Samples
(10 ms). Der Audio-Thread allokiert nie und nimmt nie einen Mutex, der vom
UI-Thread gehalten werden könnte; Parameteränderungen kommen über atomare Werte
oder eine lock-freie Queue.

## Threads

| Thread | Aufgabe | Priorität |
|---|---|---|
| UI | Slint-Eventloop, zeichnet nur bei Änderungen | normal |
| Grafik | Compositor + Vorschau, getaktet über `QueryPerformanceCounter` | erhöht (MMCSS „Capture“) |
| Audio | WASAPI-Ereignisse, Filter, Mixer | MMCSS „Pro Audio“ |
| Encoder (je Ausgabe) | Encoder-Pakete abholen, an Muxer geben | normal |
| Ausgabe (je Ausgabe) | Netzwerk / Datei-I/O, Reconnect | normal |

Eine gemeinsame Uhr (QPC) liefert Zeitstempel für Video und Audio; daraus
entsteht die A/V-Synchronisation. Audio ist die Referenz, Video-Frames werden
bei Bedarf dupliziert oder verworfen, nie das Audio gedehnt.

## Crates

| Crate | Inhalt | Plattform | Status |
|---|---|---|---|
| `crest-core` | Szenen, Quellen, Gruppen, Transform, Profile, Validierung, sichere Speicherung | alle | **umgesetzt + getestet** |
| `crest-audio` | Gain, Pegelmesser, Noise Gate, Kompressor | alle | **umgesetzt + getestet** |
| `crest-platform` | Credential Manager, GPU-/Monitor-Erkennung über DXGI, Prozess-RAM | Windows | **umgesetzt**, Laufzeittest in CI |
| `crest-render` | D3D11-Compositor, Vorschau-Swapchain, Bildschirmaufnahme, Bild-Loader, Render-Thread | Windows | **Stage 4 umgesetzt**, Pixel-Tests auf Windows-CI |
| `crest-capture` | Fenster/Spiel (WGC), Webcam (Media Foundation) | Windows | Stage 5 (DXGI-Bildschirmaufnahme liegt bereits in `crest-render`) |
| `crest-encode` | FFmpeg-Anbindung, Encoder-Erkennung | Windows | Stage 7 |
| `crest-output` | Aufnahme-Muxer, RTMP/SRT, Reconnect | Windows | Stage 7/8 |
| `crest-app` | Slint-Oberfläche, Verdrahtung, Speicherort | Windows (läuft zum Testen auch unter Linux) | **Stage 3 umgesetzt** |

Plattformunabhängige Logik wird bewusst von Windows-Code getrennt: so lässt
sie sich überall testen, und der Windows-Teil bleibt dünn.

## Aufnahme-Sicherheit

Standardformat ist **MKV** oder **fragmentiertes MP4**. Beide bleiben lesbar,
wenn das Programm oder der PC abstürzt. Nach dem Stoppen wird auf Wunsch
verlustfrei (ohne Neu-Encoding) zu normalem MP4 umgemuxt.

## Plugin-System (Plan für Stage 10)

Zwei Stufen, damit Plugins die App nicht abstürzen lassen:

1. **WASM-Plugins** (Wasmtime, Sandbox): Automatisierung, Overlays, Audio- und
   Videofilter auf CPU-Daten. Ein Manifest listet Berechtigungen (Dateizugriff,
   Netzwerk, Szenensteuerung); der Nutzer bestätigt sie bei der Installation.
   Absturz eines Plugins = Plugin wird deaktiviert, App läuft weiter.
2. **Native Plugins** (DLL mit versioniertem C-ABI) nur für Dinge, die direkten
   GPU-Zugriff brauchen (eigene Quellen, Encoder). Werden in der Oberfläche
   klar als „volles Vertrauen“ markiert. ABI-Version wird beim Laden geprüft.

## Lizenz-Hinweis

FFmpeg wird als LGPL-Build dynamisch gelinkt. Slint ist für Open-Source-Projekte
unter GPLv3 oder unter der kostenlosen „Royalty-free“-Lizenz für Desktop-Apps
nutzbar. Die Projektlizenz ist noch nicht festgelegt – das muss vor dem ersten
Release entschieden werden.

## Messen statt behaupten

- Jede Leistungsaussage in Doku oder Release-Notes braucht eine Messung mit
  Hardware, Einstellungen und Methode.
- `cargo run --release -p crest-audio --example dsp_bench` misst die DSP-Kosten.
- Ab Stage 4 kommt ein Messwerkzeug für RAM (Working Set / Private Bytes),
  CPU-Zeit und GPU-Last, ab Stage 11 der Vergleich mit OBS unter gleichen
  Bedingungen (gleiche Szene, Auflösung, Encoder, Bitrate).
