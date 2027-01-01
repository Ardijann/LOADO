# LOADO

**Videos und Audio herunterladen – schnell, lokal und ohne Konto. Auch für KIs.**

LOADO ist eine Windows-App für YouTube, TikTok, Instagram, X, Facebook, Vimeo, Twitch, SoundCloud und
[viele weitere Seiten](https://github.com/yt-dlp/yt-dlp/blob/master/supportedsites.md). KI-Programme wie Claude, Codex oder
Cursor können LOADO direkt benutzen, statt sich selbst einen Downloader zu schreiben.

*In short: a Windows desktop downloader (German UI) that doubles as an MCP server and command line tool, so AI agents can
download media without writing their own scripts.*

![LOADO](assets/screenshot.png)

## Was LOADO kann

- **Link einfügen, herunterladen.** Beste Qualität bis 8K, überall abspielbares MP4, feste Auflösung, MP3 oder M4A.
- **Playlists, Kanäle und mehrere Links auf einmal**, mit Auswahl der Videos.
- **YouTube-Suche** direkt im Link-Feld.
- **Player mit Einzelbild-Auswahl** (als PNG, JPG oder WebP in Originalqualität) **und Transkript.**
- **Kümmert sich selbst:** Unterbrochene Downloads gehen beim nächsten Start weiter. Schlägt etwas fehl, holt LOADO frische
  Links oder eine neuere Download-Engine und versucht es noch einmal.
- **Läuft neben der Uhr weiter** und meldet sich, wenn alles fertig ist.
- **Aktualisiert sich auf Knopfdruck**, sobald es hier eine neue Version gibt.

Nicht möglich sind private, altersbeschränkte oder kopiergeschützte Videos und alles, was eine Anmeldung verlangt.

## Installieren

Was in welcher Version dazukam, steht in der [Änderungsliste](CHANGELOG.md).

Unter [Releases](../../releases/latest) die Datei `LOADO_…_x64-setup.exe` laden und öffnen. Administratorrechte sind nicht
nötig. LOADO ist nicht signiert; Windows zeigt deshalb beim ersten Start einen Hinweis („Weitere Informationen“ →
„Trotzdem ausführen“).

Ab 2.2 bietet LOADO neue Versionen selbst an (es fragt dafür zweimal am Tag bei GitHub nach). Verbundene KI-Programme nach
einem Update einmal neu starten, damit sie LOADO wieder erreichen.

## Für KIs

### Verbinden

*Einstellungen → KI-Zugriff → Verbinden* trägt LOADO bei Claude Desktop, Claude Code, Codex, Cursor, VS Code (GitHub
Copilot) oder Gemini CLI ein. Für jedes andere Programm mit MCP genügt dieser Eintrag („Eintrag kopieren“ liefert ihn mit
dem richtigen Pfad):

```json
{
  "mcpServers": {
    "loado": { "command": "C:\\Users\\…\\AppData\\Local\\LOADO\\loado.exe", "args": ["--mcp"] }
  }
}
```

| Werkzeug | Zweck |
|---|---|
| `download` | Ein oder mehrere Links, Format, Ausschnitt (`start`/`end`), Playlist-Auswahl, Zielordner. Antwortet mit dem Dateipfad. |
| `wait_for_downloads` | Auf längere Downloads warten |
| `get_video_info` | Titel, Dauer, Kapitel, Qualitäten oder die Videos einer Playlist |
| `search_videos` | YouTube durchsuchen |
| `list_downloads`, `cancel_download`, `retry_download` | Ansehen, abbrechen, erneut versuchen |

LOADO muss dafür nicht offen sein; es startet bei Bedarf im Hintergrund.

### Terminal

Der Befehl lässt sich in den Einstellungen einschalten:

```bash
loado download https://youtu.be/… --format mp3
loado download https://youtu.be/… --start 1:20 --end 2:05 --folder . --json
loado search "big buck bunny"
loado help
```

Ergebnisse stehen auf stdout, Fortschritt auf stderr. Exit-Code 0: alles geladen, 1: etwas ist fehlgeschlagen, 2: falscher
Aufruf.

### Was KIs dürfen

- Der Schalter „KIs dürfen LOADO benutzen“ sperrt alles sofort.
- Gespeichert wird im Download-Ordner. Will eine KI in einen anderen Ordner speichern, fragt LOADO einmal nach; die
  Erlaubnis lässt sich in den Einstellungen zurücknehmen. System- und Netzwerkordner sind immer gesperrt.
- Die Verbindung läuft über eine Named Pipe, die nur Programme auf diesem Computer annimmt.

## Aufbau

| Teil | Technik |
|---|---|
| App | [Tauri 2](https://v2.tauri.app) (Rust, WebView2) |
| Oberfläche | React 19, TypeScript, Tailwind CSS 4 |
| Download-Engine | [yt-dlp](https://github.com/yt-dlp/yt-dlp) mit [Deno](https://deno.com) |
| Zusammenfügen, Umwandeln | [FFmpeg](https://ffmpeg.org) |

```
src/                    Oberfläche
  views/, components/   Seiten und Bausteine
  lib/api.ts            einzige Schnittstelle zum Rust-Kern
src-tauri/src/          Kern
  commands.rs           alle Befehle, die die Oberfläche aufrufen darf
  platform.rs           Seiten erkennen, Links prüfen
  infocache.rs          Video-Infos nur einmal abfragen
  downloads.rs          Warteschlange, Fortschritt, Wiederholen, Fortsetzen
  ytdlp.rs, updater.rs  Starten und Aktualisieren von yt-dlp
  new_version.rs        neue Versionen von LOADO selbst
  media.rs, preset.rs   Vorschau-Daten, Qualitätsstufen
  clip.rs               exakte Ausschnitte
  search.rs             YouTube-Suche
  preview.rs            Player und Einzelbilder
  captions.rs           Transkript aus Untertiteln
  mcp.rs, cli.rs        MCP-Server (`--mcp`) und Terminal-Befehl (`--cli`)
  answers.rs            Antworttexte für beide
  bridge.rs, ipc.rs     Verbindung zur laufenden App (Named Pipe)
  clients.rs            Eintrag in den KI-Programmen
  folders.rs            Ordner-Erlaubnis für KIs
  background.rs         Symbol neben der Uhr, Autostart, Benachrichtigung
src-tauri/cli/          kleines Konsolenprogramm `loado`
```

Die Oberfläche hat keinen direkten Datei- oder Prozesszugriff; alles läuft über `commands.rs`.

## Entwickeln (Windows)

Nötig sind Node.js 22+, pnpm, Rust (MSVC) und die Visual Studio Build Tools.

```bash
pnpm install
pnpm fetch-tools      # yt-dlp, FFmpeg, Deno laden (Versionen in scripts/tools.json, mit Prüfsummen)
pnpm tauri dev
```

```bash
pnpm test                                               # Oberfläche
cargo test --manifest-path src-tauri/Cargo.toml         # Kern
cargo test --manifest-path src-tauri/Cargo.toml -- --ignored live_   # echte Abfragen an die Plattformen
```

Die Ende-zu-Ende-Tests steuern die echte App. Jeder startet eine eigene, abgeschottete Instanz; sie können gleichzeitig
laufen und berühren ein installiertes LOADO nicht:

```bash
pnpm tauri build --debug --no-bundle
node tests/e2e/ui.mjs
node tests/e2e/player.mjs
node tests/e2e/downloads.mjs
node tests/e2e/resume.mjs
node tests/e2e/ai.mjs
node tests/e2e/cli.mjs
node tests/e2e/update.mjs
```

`pnpm tauri build` erzeugt den Installer unter `src-tauri/target/release/bundle/nsis/`. Ein Tag wie `v2.1.0` lässt GitHub
Actions einen Release-Entwurf damit anlegen. Sobald er veröffentlicht ist, bietet jedes LOADO ihn an; die Dateinamen und
`SHA256SUMS.txt` müssen deshalb bleiben, wie sie sind.

Einstellungen liegen in `%APPDATA%\app.loado.desktop`, Verlauf und neuere yt-dlp-Versionen in
`%LOCALAPPDATA%\app.loado.desktop`.

## Rechtliches

LOADO steht unter der [MIT-Lizenz](LICENSE); mitgelieferte Programme siehe [THIRD-PARTY-NOTICES](THIRD-PARTY-NOTICES.md).
Lade nur herunter, was du herunterladen darfst: Urheberrecht und die Bedingungen der jeweiligen Plattform gelten auch hier.
