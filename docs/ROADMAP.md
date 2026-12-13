# Roadmap

Ehrlicher Stand. „Fertig“ heißt: gebaut, getestet, dokumentiert.

| Stage | Inhalt | Status |
|---|---|---|
| 1 | Repo-Inspektion, Architektur | ✅ fertig – `docs/ARCHITECTURE.md` |
| 2 | Workspace, Build, CI | ✅ fertig – Cargo-Workspace, GitHub Actions (Windows + Linux) |
| 3 | Fenster + Design-System | 🟡 Design-System definiert (`docs/DESIGN-SYSTEM.md`), Oberfläche noch nicht gebaut |
| 4 | Rendering + Vorschau | ⬜ offen |
| 5 | Szenen + Quellen | 🟡 Datenmodell fertig (`crest-core`), Capture fehlt |
| 6 | Audio | 🟡 DSP fertig (`crest-audio`: Gain, Pegel, Gate, Kompressor), WASAPI + RNNoise fehlen |
| 7 | Aufnahme | 🟡 Profile + Validierung fertig, Encoder/Muxer fehlen |
| 8 | Streaming | 🟡 Profile + sichere Key-Speicherung fertig, Ausgabe fehlt |
| 9 | Performance-Dashboard | 🟡 GPU-/Monitor-Erkennung fertig |
| 10 | Plugins | ⬜ geplant (siehe Architektur) |
| 11 | Tests + Benchmark gegen OBS | ⬜ offen |

## Was heute wirklich funktioniert

- **Szenensammlung:** Szenen anlegen, umbenennen, löschen, verschieben,
  duplizieren; Quellen (Bildschirm, Fenster, Spiel, Webcam, Bild, Video, Text,
  Mikrofon, Desktop-Audio) als Konfiguration; Items platzieren, verschieben,
  skalieren, drehen, zuschneiden, ein-/ausblenden, gruppieren, auflösen.
- **Absturzsicheres Speichern** mit automatischem Backup.
- **Profile** für Video, Aufnahme und Stream mit Prüfung aller Werte.
- **Audio-Filter:** Lautstärke ohne Knacken, Pegelmesser mit Clip-Anzeige,
  Noise Gate mit Hold, Kompressor mit Soft-Knee.
- **Stream-Keys** im Windows Credential Manager.
- **Twitch-App registriert** (öffentlicher Client, Client-ID im Code unter
  `crest-core::services`). Der Gerätecode-Login wurde am 13.12.2026 gegen
  Twitch getestet; der Login-Ablauf in der App folgt in Stage 8.
- **GPU- und Monitor-Erkennung** über DXGI.

## Gemessen

| Was | Ergebnis | Maschine |
|---|---|---|
| DSP-Kette (Gain → Gate → Kompressor → Meter), Stereo 48 kHz | 0,21 % eines CPU-Kerns (60 s Audio in 125 ms, Median aus 5 Läufen) | Cloud-VM, Intel Xeon 2,1 GHz, 13.12.2026 |

Auf dem Ziel-PC nachmessen: `cargo run --release -p crest-audio --example dsp_bench`
