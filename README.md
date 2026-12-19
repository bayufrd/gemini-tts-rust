# gemini-tts-rs

Aplikasi desktop **macOS (Intel `x86_64`)** native berbasis **Rust (`egui` / `eframe` + `rodio`)** untuk membuat voice-over menggunakan **Google Gemini TTS** (`gemini-3.8-flash-tts` dan model TTS lainnya) — ringan, cepat, dan tanpa Electron, WebView, atau browser Brave.

- Ukuran bundle `.app`: **7.9 MB** (`Mach-O 64-bit executable x86_64`)
- Penggunaan RAM saat idle: **~45 MB** (`RSS 45840 KB`)
- Penyimpanan API Key: **macOS Keychain** (bukan plaintext)
- Database lokal: **SQLite** (`~/Library/Application Support/gemini-tts-rs/gemini-tts.db`)
- Dibuat oleh **bayufrd** — [dastrevas.com](https://dastrevas.com)

## Tentang

`gemini-tts-rs` terinspirasi dari pendekatan ringan ala `ytm-rs`, dibangun untuk menggantikan workflow membuka tab browser Google AI Studio saat memproduksi naskah voice-over sehari-hari.

Komunikasi langsung menggunakan **Gemini API resmi (`v1beta`)**:
- `GET /v1beta/models` — daftar model TTS dinamis
- `GET /v1beta/voices` — katalog lengkap **2.150+ suara** (termasuk `en-us-mako`, `Kore`, `Charon`, dll.) dengan pagination dan cache lokal
- `POST /v1beta/models/{model}:generateContent` — sintesis suara Single & Multi-speaker, gaya bicara lewat `speech_metadata.style`, dan konversi otomatis raw PCM (`audio/l16`) ke WAV (`audio/wav`)

## Fitur Utama

- **Tampilan Warm-Light Studio (`framed-sheet`):** L-frame kertas hangat dengan sheet editor putih terangkat, font sistem macOS San Francisco (`SFNS.ttf`), dan ikon vektor custom.
- **Single & Multi-Speaker:** toggle cepat untuk narasi tunggal maupun dialog banyak pembicara.
- **Style & Tag Vokal:** kolom **Style** terpisah (dikirim via `speech_metadata.style`, tidak dibaca literal) dan 9 tombol sisip cepat (`<short pause>`, `<long pause>`, `<breath>`, `<laugh>`, `<chuckle>`, `<sigh>`, `<gasp>`, `<whisper>`, `<cough>`).
- **2.150+ Suara & Pencarian Live:** pencarian instan di katalog suara `/v1beta/voices` dengan cache lokal offline (`voices_cache.json`).
- **Fallback 2 API Key Otomatis:** simpan API Key Akun 1 (Primary) dan Akun 2 (Fallback) di macOS Keychain. Jika Akun 1 terkena limit/error (`401`, `403`, `429`, `5xx`, atau error jaringan), request otomatis dicoba ulang dengan Akun 2.
- **Audio Player Native (`rodio`):** Play/Pause, progress bar waveform 80 bar, pengaturan kecepatan (`0.9×`–`1.5×`).
- **Folder Output & Save As Native:** pilih folder output default lewat Finder, atau ekspor file spesifik lewat dialog Save As macOS dan reveal di Finder.
- **Riwayat & Log SQLite:** melacak seluruh audio yang dibuat, HTTP status code, latensi (ms), dan error API langsung di dalam aplikasi.

## Arsitektur

```mermaid
flowchart LR
    UI["tts-app (egui / eframe)\nWarm-Light Studio UI"] -->|"mpsc worker thread"| API["tts-api\nGemini v1beta Client"]
    UI -->|"playback"| Audio["rodio\nNative Audio Engine"]
    UI -->|"dialog native"| OS["macOS osascript\nOpen / Save As / Folder"]
    API -->|"HTTPS via curl"| Gemini["Google Gemini API\n/v1beta/models, /voices, :generateContent"]
    UI --> Core["tts-core\nModels, WAV, Storage"]
    Core --> Keychain["macOS Keychain\n(security CLI)"]
    Core --> SQLite["SQLite Lokal\ngemini-tts.db"]
    Core --> Files["File Audio .wav\n& voices_cache.json"]
```

### Struktur Workspace

```text
gemini-tts-rs/
├── Cargo.toml                  # Workspace root
├── crates/
│   ├── tts-core/               # Model data, macOS Keychain, SQLite history/logs, helper WAV
│   ├── tts-api/                # Client Gemini API v1beta (models, voices, generateContent)
│   └── tts-app/                # Binary desktop egui/eframe + audio player rodio + ikon vektor
├── scripts/
│   ├── build_macos_app.sh      # Build release & pasang /Applications/gemini-tts-rs.app
│   └── uat_test.py             # Suite UAT/QA/QC (mock Gemini server + Keychain)
└── docs/
    ├── superpowers/specs/      # Dokumen desain
    └── mockups/                # Mockup HTML awal
```

Prinsip desain: `tts-core` dan `tts-api` tidak bergantung pada GUI (`egui`), sehingga mudah dipakai ulang jika nanti dibuat companion app (mis. WebView/Tauri atau target OS lain).

## Dukungan Platform

| Platform | Arsitektur | Status |
| --- | --- | --- |
| **macOS Intel** (MacBook Pro Intel, macOS 12+) | `x86_64` | **Teruji & berjalan lancar (Work)** |
| macOS Apple Silicon | `arm64` | Belum diuji langsung (bisa di-build dari source) |
| Linux / Windows | `x86_64` | Belum diuji (Keychain/dialog saat ini khusus macOS) |

## Kebutuhan

- macOS (teruji di Intel `x86_64`, macOS 12+)
- Rust & Cargo (`rustc 1.100.1+` / `cargo`)
- Tool bawaan macOS: `curl`, `security` (Keychain), `sqlite3`, `osascript`
- Gemini API Key dari [Google AI Studio](https://aistudio.google.com/)

## Build & Install

```bash
git clone git@github.com:bayufrd/gemini-tts-rust.git
cd gemini-tts-rust
cargo build --release
./scripts/build_macos_app.sh
```

Script di atas meng-compile release binary, membuat `dist/gemini-tts-rs.app`, dan memasangnya ke `/Applications/gemini-tts-rs.app`.

## Cara Menjalankan

1. **Terminal:**
   ```bash
   open /Applications/gemini-tts-rs.app
   ```
2. **Spotlight:** tekan `Cmd + Space` → ketik `gemini-tts-rs` → Enter.
3. **Finder:** buka folder **Applications** → double-click **gemini-tts-rs**.
4. **Mode pengembangan (tanpa install `.app`):**
   ```bash
   cargo run --release -p tts-app
   ```

## Konfigurasi & Lokasi Data Lokal

1. Klik **Set API Key** di pojok kanan atas aplikasi.
2. Masukkan **API Key Utama (Akun 1)** dan opsional **API Key Fallback (Akun 2)** → klik **Simpan**.
3. Pilih **Folder output default** menggunakan tombol **Pilih…** (default: `~/Music/gemini-tts`).

Lokasi penyimpanan lokal:
- **API Key:** macOS Keychain (service `gemini-tts-rs`, account `gemini-api-key` dan `gemini-api-key-2`)
- **Database SQLite:** `~/Library/Application Support/gemini-tts-rs/gemini-tts.db`
- **Cache katalog suara:** `~/Library/Application Support/gemini-tts-rs/voices_cache.json`
- **File audio `.wav`:** sesuai folder output default yang dikonfigurasi

## Hasil Testing

Diuji pada **MacBook Pro Intel (`x86_64`)**:

- **Unit test Rust (`cargo test`):** **10/10 passed** (`tts-core`: 6/6, `tts-api`: 4/4)
  - Masking API key, strip tag vokal, estimasi durasi, validasi Single/Multi-speaker
  - Konversi & durasi header RIFF/WAV dari raw PCM `audio/l16`
  - Persistensi & hapus riwayat SQLite
  - Builder payload Gemini `v1beta` (termasuk `speech_metadata.style`) & parser model/audio
- **End-to-end live test ke Gemini API `v1beta`:**
  - `GET /v1beta/models`: memuat **5 model TTS aktif** (`722 ms`)
  - `GET /v1beta/voices`: memuat **2.150 suara** + cache lokal (termasuk `en-us-mako`)
  - `POST :generateContent` (`gemini-3.8-flash-tts`, Single Speaker, `id-ID`, `speech_metadata.style`): **HTTP 200**, output `.wav` valid dan dapat diputar native di `rodio`
- **UAT suite (`scripts/uat_test.py`):** **14/14 passed** (termasuk skenario Keychain asli, custom output folder, tracking log SQLite, auto-wrap PCM ke WAV, dan fallback otomatis Akun 1 kena `429` → Akun 2 berhasil)
- **Bundle & memori live:** `dist/gemini-tts-rs.app` (**7.9 MB**, `x86_64`), RAM idle **~45 MB**

Menjalankan ulang unit test:
```bash
cargo test
```

## Tentang Pembuat

Dikembangkan oleh **bayufrd** — [https://dastrevas.com](https://dastrevas.com)

## Lisensi

MIT
