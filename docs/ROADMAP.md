# Roadmap

Ehrlicher Stand. „Fertig“ heißt: gebaut, getestet, dokumentiert.

| Stage | Inhalt | Status |
|---|---|---|
| 1 | Repo-Inspektion, Architektur | ✅ fertig – `docs/ARCHITECTURE.md` |
| 2 | Workspace, Build, CI | ✅ fertig – Cargo-Workspace, GitHub Actions (Windows + Linux) |
| 3 | Fenster + Design-System | ✅ fertig – `crest-app` (Slint), Design-Tokens, eigene Icons, Szenen-/Quellen-Panel, Autosave, RAM-Anzeige |
| 4 | Rendering + Vorschau | ✅ fertig – `crest-render`: D3D11-Compositor, Live-Vorschau, Bildschirmaufnahme (DXGI), Bilder (WIC) |
| 5 | Szenen + Quellen | 🟡 5a + Fenster/Spiel fertig. Offen: Webcam, Video, Text, Größe per Anfasser |
| 6 | Audio | 🟡 DSP fertig (`crest-audio`: Gain, Pegel, Gate, Kompressor), WASAPI + RNNoise fehlen |
| 7 | Aufnahme | 🟡 Profile + Validierung fertig, Encoder/Muxer fehlen |
| 8 | Streaming | 🟡 Profile + sichere Key-Speicherung fertig, Ausgabe fehlt |
| 9 | Performance-Dashboard | 🟡 GPU-/Monitor-Erkennung fertig |
| 10 | Plugins | ⬜ geplant (siehe Architektur) |
| 11 | Tests + Benchmark gegen OBS | ⬜ offen |

## Was heute wirklich funktioniert

- **Die App startet** (`crest-studios.exe`): Szenen-Panel, Quellen-Panel,
  Vorschau-Rahmen in Leinwandgröße, Statusleiste mit echtem RAM-Verbrauch.
  Szenen hinzufügen, umbenennen (Doppelklick oder Stift), duplizieren,
  verschieben, löschen (mit Bestätigung); Quellen über „+“ hinzufügen,
  umbenennen, ein-/ausblenden, sperren, verschieben, entfernen. Alles wird
  sofort nach `%APPDATA%\Crest Studios\scenes\standard.json` gespeichert.
  Kaputte Dateien werden beiseitegelegt, nie überschrieben.
- **Live-Vorschau (Stage 4):** Die aktive Szene wird auf der GPU
  zusammengesetzt (Position, Skalierung, Drehung, Zuschnitt, Gruppen,
  Transparenz) und direkt in einem eigenen Vorschaufenster angezeigt – ohne
  Umweg über den Arbeitsspeicher. **Bildschirm**-Quellen zeigen den
  Hauptmonitor live und werden beim Hinzufügen automatisch eingepasst.
  **Bild**-Quellen werden angezeigt, sobald ein Pfad gesetzt ist.
  Statusleiste: Render-FPS, Zeit pro Frame, Grafikkarte.
- **Eigenschaften-Panel (Stage 5a):** Position, Breite/Höhe in %, Drehung und
  Zuschnitt als Zahlen (deutsches Komma geht), „Einpassen“ und
  „Zurücksetzen“. Bildschirm: Monitor wählen, Mauszeiger an/aus. Bild:
  Windows-Datei-Dialog.
- **In der Vorschau arbeiten:** Klick wählt die oberste Quelle unter dem
  Mauszeiger aus (auch gedrehte), Ziehen verschiebt sie – auch in Gruppen –
  und rastet an Rändern und Mitte der Leinwand ein. Gesperrte Quellen lassen
  sich auswählen, aber nicht verschieben. Die Auswahl hat eine goldene
  Umrandung, die nur in der Vorschau erscheint, nie in Aufnahme oder Stream.
- **Mauszeiger** wird in der Bildschirmaufnahme mitgezeichnet (farbige,
  schwarz-weiße und maskierte Zeiger).
- **Fenster- und Spiel-Aufnahme (Stage 5b):** über Windows Graphics Capture
  (offizielle API, keine Code-Injection → kein Anti-Cheat-Problem). Fenster
  aus einer Liste wählen; Crest merkt sich Programm, Fensterklasse und Titel
  und findet das Fenster nach einem Neustart des Programms wieder (alle 3 s
  neuer Versuch, solange es nicht läuft). Fenstergröße darf sich ändern.
  Spiele am besten im Modus „Randloses Fenster“. Unter Windows 10 zeichnet
  das System einen gelben Rahmen um das aufgenommene Fenster, unter
  Windows 11 schaltet Crest ihn ab.
- **Noch nicht:** Webcam, Video, Text (Stage 5c); Größe mit
  Anfassern in der Vorschau ändern; mehrere Quellen gleichzeitig auswählen
  und per Maus gruppieren.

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
| Compositor-Thread, 1 Bild-Quelle, 320×180 @ 30 FPS | 30,9 FPS, 0,27 ms CPU-Zeit pro Frame | GitHub-Windows-Runner, Software-Renderer (Microsoft Basic Render Driver), 13.12.2026 |
| App im Leerlauf, Release-Build, 4 Szenen / 7 Quellen | ca. 58–61 MB privat, ca. 144–146 MB Arbeitssatz | Linux-VM unter Xvfb mit Software-OpenGL (Mesa llvmpipe), 13.12.2026 – **auf Windows nicht vergleichbar**, dort neu messen (Statusleiste) |

Auf dem Ziel-PC nachmessen: `cargo run --release -p crest-audio --example dsp_bench`
