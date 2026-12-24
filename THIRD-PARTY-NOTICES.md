# Mitgelieferte Programme

LOADO selbst steht unter der [MIT-Lizenz](LICENSE). Der Installer enthält außerdem diese eigenständigen Programme.
LOADO startet sie als getrennte Prozesse und verändert sie nicht. Die Dateien selbst liegen nicht in diesem
Repository; `pnpm fetch-tools` lädt sie von den Projekten und prüft ihre Prüfsummen.

| Programm | Lizenz | Quellcode |
|---|---|---|
| [yt-dlp](https://github.com/yt-dlp/yt-dlp) | Unlicense; das fertige Windows-Paket enthält GPLv3+-Bestandteile und steht als Ganzes unter GPLv3+ ([Übersicht](https://github.com/yt-dlp/yt-dlp/blob/master/THIRD_PARTY_LICENSES.txt)) | <https://github.com/yt-dlp/yt-dlp> |
| [FFmpeg](https://ffmpeg.org) (LGPL-Build von BtbN, dynamisch gelinkt) | LGPLv3, Text liegt als `binaries/ffmpeg/LICENSE.txt` bei | <https://git.ffmpeg.org/ffmpeg.git>, Build: <https://github.com/BtbN/FFmpeg-Builds> |
| [Deno](https://deno.com) | MIT | <https://github.com/denoland/deno> |

Die verwendeten Rust- und JavaScript-Bibliotheken stehen in `src-tauri/Cargo.lock` und `pnpm-lock.yaml`. Sie stehen
unter freizügigen Lizenzen (überwiegend MIT und Apache 2.0) sowie vereinzelt unter der MPL 2.0.
