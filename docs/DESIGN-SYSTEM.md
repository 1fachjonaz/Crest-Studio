# Crest Studios – Design-System

Version 0.2 · umgesetzt in `crates/crest-app/ui/` (Tokens: `theme.slint`,
Icons: `icons.slint`). Jede Farbe, Schrift und jeder Abstand in
der Oberfläche kommt aus diesem Dokument. Neue Werte werden hier eingetragen,
bevor sie im Code auftauchen.

## Idee: „Mondnacht im Studio“

Crest gehört zur Mooncrest Group. Die Oberfläche ist ein nächtliches
Anime-Studio: tiefes Tinten-Navy, silberblaues Licht, ein einziger warmer
Mondgold-Akzent. Vorbild sind Anime-Titelkarten und Mecha-HUDs – klare Kanten,
feine Linien, präzise Typografie – nicht verspielte Dekoration.

**Das Erkennungszeichen ist der „Crest-Schnitt“:** eine 45°-abgeschnittene
Ecke oben rechts an Panels und primären Buttons. Er ersetzt große Rundungen
und Glow-Effekte und macht Crest auf den ersten Blick wiedererkennbar.

Was es bewusst **nicht** gibt: Verläufe als Flächenfüllung, Glassmorphism,
Glühen, große abgerundete Karten, Deko ohne Funktion, große Leerflächen.

## Farben

### Flächen (dunkles Standard-Theme)

| Token | Hex | Verwendung |
|---|---|---|
| `ink-950` | `#0B0F1A` | App-Hintergrund, Vorschau-Rand |
| `ink-900` | `#101522` | Panels (Mooncrest Midnight Navy) |
| `ink-800` | `#171D2E` | Erhöhte Flächen: Listeneinträge bei Hover, Eingabefelder |
| `ink-700` | `#222A3F` | Gedrückt, ausgewählte Zeile (mit Akzentlinie) |
| `line` | `#2A3350` | 1-px-Trennlinien und Rahmen |
| `line-strong` | `#3A4566` | Rahmen von Eingabefeldern, Fokus-Basis |

### Text

| Token | Hex | Verwendung | Kontrast auf `ink-900` |
|---|---|---|---|
| `text-hi` | `#D9E0EB` | Haupttext (Mooncrest Silver Blue) | 13,7 : 1 |
| `text-mid` | `#9AA5BC` | Beschriftungen, sekundäre Infos | 7,4 : 1 |
| `text-low` | `#6B7691` | Platzhalter, deaktiviert – nie für wichtigen Text | 4,0 : 1 |

Berechnet nach WCAG 2.1. `text-hi` und `text-mid` erfüllen AA (≥ 4,5 : 1)
deutlich. Alle Akzent- und Statusfarben unten liegen auf `ink-900` zwischen
5,2 : 1 (`live`) und 10,9 : 1 (`moon`); dunkler Text auf `moon` hat 11,4 : 1.

### Akzent und Status

| Token | Hex | Bedeutung – und nur diese |
|---|---|---|
| `moon` | `#F2C14E` | Auswahl, Fokus, aktive Szene, primäre Aktion |
| `moon-dim` | `#8C7234` | Akzent auf gedrückten/inaktiven Flächen |
| `live` | `#FF3D4F` | LIVE und REC – sonst nirgends |
| `ok` | `#4FD1A5` | Verbindung gut, Speichern erfolgreich |
| `warn` | `#FF9F43` | Dropped Frames, hohe Last, Reconnect |
| `info` | `#7AB8FF` | Hinweise, Links |

Regel: Rot bedeutet bei Crest immer „du bist auf Sendung / es wird
aufgenommen“. Fehler werden mit `warn` plus Text angezeigt, nicht mit Rot.

### Optionale Anime-Themes

Themes tauschen nur `moon`, `moon-dim` und das Hintergrundbild der leeren
Vorschau/Startseite – nie Status-Farben, Abstände oder Schriften.

| Theme | Akzent | Stimmung |
|---|---|---|
| Mondnacht (Standard) | `#F2C14E` | Gold auf Navy |
| Sakura | `#F28DB2` | Kirschblüte |
| Neon-Gasse | `#57E1E6` | Cyberpunk-Stadt bei Nacht |
| Abendrot | `#FF8A5C` | Sonnenuntergang über der Stadt |

## Schrift

| Rolle | Schrift | Größe / Gewicht |
|---|---|---|
| UI-Text | **M PLUS 1p** (OFL, japanisch inspirierte Geometrie, volle Umlaute) | 13 px / 400 |
| Beschriftungen, Panel-Titel | M PLUS 1p, Versalien, Laufweite +6 % | 11 px / 700 |
| Überschriften in Dialogen | M PLUS 1p | 18 px / 700 |
| Zahlen (FPS, Bitrate, dB, Zeit) | **JetBrains Mono** (OFL), Tabellenziffern | 12 px / 500 |

Nur diese zwei Familien. Beide werden mit der App ausgeliefert, damit es auf
jedem PC gleich aussieht.

## Abstände und Raster

Basiseinheit **4 px**. Erlaubte Werte: 4, 8, 12, 16, 24, 32.

- Panel-Innenabstand: 8 px
- Listenzeile: 28 px hoch (dicht, viele Szenen/Quellen sichtbar)
- Toolbar-Höhe: 36 px
- Abstand zwischen Panels: 4 px Fuge in `ink-950`; jedes Panel hat 1 px Rahmen
  (`line`). Die Fuge macht den Crest-Schnitt sichtbar.

## Formen

- Eckenradius: **2 px** für Eingabefelder und Listeneinträge, **0 px** für Panels.
- Crest-Schnitt: 8 px an Panels, 6 px an primären Buttons.
- Rahmen immer 1 px. Fokus: 1 px `moon` + 1 px Abstand nach außen.
- Keine Schatten innerhalb des Hauptfensters; nur schwebende Elemente
  (Kontextmenü, Dialog, Toast) bekommen einen harten Schatten
  `0 4 px 0 #05070D`.

## Icons

Eigenes Set, 16 × 16 px Raster, 1,5 px Strich, eckige Linienenden, keine
Füllungen außer bei aktiven Zuständen. Jede Quellenart hat ein eigenes Icon
(Bildschirm, Fenster, Spiel, Webcam, Bild, Video, Text, Mikro, Desktop-Audio).
Keine Icon-Bibliothek von der Stange.

## Bewegung

| Token | Dauer | Kurve | Wofür |
|---|---|---|---|
| `fast` | 90 ms | ease-out | Hover, Fokus, Umschalter |
| `base` | 160 ms | ease-out | Panels auf/zu, Dropdowns |
| `scene` | 220 ms | cubic-bezier(.2,.8,.2,1) | Hervorhebung der aktiven Szene |

Animationen nur, wenn sie einen Zustandswechsel erklären. Während LIVE/REC
gibt es keine dekorativen Animationen. Die Einstellung „Bewegung reduzieren“
von Windows wird respektiert.

## Komponenten (Zustände)

Jede interaktive Komponente definiert: **normal, hover, gedrückt, fokussiert,
deaktiviert**, und wo nötig **ausgewählt** und **Fehler**.

| Komponente | Normal | Hover | Gedrückt | Ausgewählt |
|---|---|---|---|---|
| Listenzeile | transparent | `ink-800` | `ink-700` | `ink-700` + 2 px `moon` links |
| Primärer Button | `moon` Fläche, `ink-950` Text, Crest-Schnitt | +8 % Helligkeit | `moon-dim` | – |
| Sekundärer Button | Rahmen `line-strong`, Text `text-hi` | `ink-800` | `ink-700` | – |
| LIVE-Button | Rahmen `live`, Text `live` „LIVE GEHEN“ | `live` 12 % Fläche | – | aktiv: `live` Fläche, Text „ON AIR · 00:12:31“ |
| Fader | Spur `ink-700`, Füllung `text-mid`, Griff `text-hi` | Griff `moon` | – | – |
| Zahlenfeld | `ink-950`, Rahmen `line-strong`, Wert in JetBrains Mono, Einheit `text-low` | – | – | fokussiert: Rahmen `moon` |
| Auswahlliste | wie Zahlenfeld, Pfeil rechts | `ink-800` | – | offene Liste: `ink-800` mit hartem Schatten |
| Schalter | 16 px Quadrat, Rahmen `line-strong` | Rahmen `text-mid` | – | an: `moon` Fläche, Haken `ink-950` |
| Auswahl in der Vorschau | 2 px `moon`-Umrandung entlang der (auch gedrehten) Kanten | – | – | – |
| Pegelanzeige | grün `ok` bis −18 dB, `warn` bis −6 dB, `live` darüber | – | – | – |

Deaktivierte Elemente: 40 % Deckkraft, Tooltip erklärt **warum**. Funktionen,
die noch nicht gebaut sind, erscheinen gar nicht – keine Platzhalter-Buttons.

## Dialoge und Benachrichtigungen

- Dialoge: max. 560 px breit, Titel links, Aktionen rechts unten, primäre
  Aktion ganz rechts. `Esc` schließt, `Enter` bestätigt.
- Toasts: unten links über dem Quellen-Panel (die Vorschau liegt als natives
  Fenster über allem rechts), 272 px, verschwinden nach 5 s (Warnungen 8 s) –
  Warnungen während des Streams bleiben stehen, bis sie gelesen sind.

## Illustrationen und Maskottchen

Anime-Artwork erscheint nur dort, wo sonst Leere wäre: Startbildschirm, leere
Vorschau („Noch keine Quelle – füge eine hinzu“), Über-Dialog, Theme-Vorschau.
Nie hinter Bedienelementen. Das Artwork wird von einem menschlichen Zeichner
erstellt und als Datei im Repo unter `assets/art/` mit Lizenz abgelegt –
keine generierten Bilder. Bis es fertig ist, bleiben diese Flächen bewusst
schlicht (Crest-Logo + Text).
