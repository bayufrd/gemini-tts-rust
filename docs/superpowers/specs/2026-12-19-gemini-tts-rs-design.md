# Desain: `gemini-tts-rs`

Tanggal: 2026-12-19
Status: Draft — menunggu persetujuan sebelum implementasi

## Tujuan & Alasan
Membuat aplikasi desktop macOS super ringan bergaya `ytm-rs` (Rust native, tanpa Electron/Brave) untuk menggantikan halaman Google AI Studio Generate Speech (`https://aistudio.google.com/u/1/generate-speech?model=gemini-3.8-flash-tts&pli=1`).

Alasan utama:
- Menghemat RAM dan tidak perlu membuka Brave hanya untuk membuat voice-over TTS.
- Mendapatkan antarmuka yang cepat, terfokus, dan siap dipakai untuk naskah (mis. file `.md`/teks biasa).
- Tetap fleksibel untuk ke depannya mendukung jalur login Google (web) lewat arsitektur dual-app tanpa membebani aplikasi native utama.

## Ruang Lingkup (Goals / Non-Goals / Anti-Goals)

### Goals (Fase 1)
- Aplikasi desktop native Rust (`egui` + `eframe` + `rodio`) bergaya ringan seperti `ytm-rs` (target ukuran binary kecil, RAM rendah).
- Terhubung ke Gemini API resmi (`v1beta`) dengan model default `gemini-3.8-flash-tts` (opsi model cadangan seperti `gemini-3.8-flash-lite-tts` dapat dipilih).
- Menyimpan Gemini API key secara aman di macOS Keychain (`keyring`), bukan plaintext.
- Editor teks verbatim dengan tombol sisip cepat inline tag (`<short pause>`, `<laugh>`, `<sigh>`, `<breath>`, `<cough>`).
- Kolom terpisah untuk *style instructions* (agar instruksi gaya bicara tidak ikut terbaca sebagai teks literal).
- Mode **Single Speaker** dan **Multi-Speaker** (daftar speaker + pilihan suara).
- Output audio **WAV (`audio/wav`)** langsung diputar di aplikasi (play/pause, seek/progress, volume) dan dapat disimpan ke file `.wav`.
- Riwayat generasi lokal sederhana (menyimpan prompt/teks + path file audio di direktori data lokal user) dan kemampuan membuka file `.md`/`.txt` sebagai input teks.
- Struktur **Cargo workspace** modular agar tema, komponen layout, tipe data, dan riwayat bisa dipakai ulang saat Fase 2 (companion app WebView/Google login) dibuat.

### Non-Goals (Fase 1)
- Tidak memanggil RPC internal tidak resmi milik web `aistudio.google.com`.
- Tidak menanamkan WebView/Chromium di dalam binary native `gemini-tts-rs` (agar RAM tetap rendah).
- Tidak membangun backend server atau sinkronisasi cloud.
- Belum mengimplementasikan voice cloning / upload audio referensi penuh di Fase 1 (ditaruh sebagai ekstensi berikutnya setelah alur TTS stabil).

### Anti-Goals
- Menggabungkan kuota UI web AI Studio dengan endpoint API resmi lewat scraping/cookie replay (berisiko CAPTCHA, sering rusak, berisiko melanggar ToS).
- Menggunakan Electron atau membundle browser penuh.

## Kendala Teknis
- Google memisahkan kuota **UI web AI Studio** (sesi akun Google di browser) dari kuota **Gemini API** (API key atau Google Cloud OAuth2). Keduanya tidak bisa digabung dalam satu panggilan API biasa.
- Target mesin utama saat ini: macOS Intel (`x86_64`), toolchain `rustc 1.100.1` / `cargo 1.100.1`.
- Endpoint `gemini-3.8-flash-tts` menggunakan API `v1beta`; teks utama diperlakukan verbatim dan response unary default berupa `audio/wav`.
- Environment agent sandbox tidak memiliki akses jaringan keluar ke GitHub / crates.io; build dan unduh dependency dijalankan di terminal lokal user.

## Pendekatan yang Dipertimbangkan

### Opsi A — Hybrid Tauri (Rust + WebView OS)
- Satu app dengan dua mode: API Key (Rust HTTP) dan Google Web (`WKWebView`).
- *Trade-off:* Bisa mengakses UI web asli langsung, tetapi UI terpisah (HTML/JS vs native) dan binary membawa beban bridge frontend/WebView.

### Opsi B — Murni Rust Native (`egui` + `rodio`) ala `ytm-rs` + Dual-App untuk Fase 2 *(Dipilih)*
- **Fase 1 (`gemini-tts-rs`):** 100% Rust native (`egui` + `eframe` + `rodio` + `reqwest` + `keyring`) untuk mode Gemini API resmi. RAM sangat rendah, ukuran kecil, cepat, konsisten dengan `ytm-rs`.
- **Fase 2 (`gemini-tts-web` — companion terpisah):** App terpisah berbasis `WKWebView` / Tauri yang membuka `https://aistudio.google.com/u/1/generate-speech?model=gemini-3.8-flash-tts&pli=1` dengan tema/header/shortcut konsisten dan berbagi direktori output/riwayat lokal.
- *Trade-off:* Tidak menyatukan kuota web dalam binary API, tetapi kedua mode tetap terisolasi bersih sehingga app utama tidak pernah menanggung RAM WebView.

### Opsi C — Native Rust + Reverse-Engineer RPC Internal Web AI Studio *(Ditolak)*
- *Alasan:* Endpoint internal Google mudah berubah, rawan challenge/CAPTCHA, dan berisiko melanggar ToS.

## Arsitektur Workspace (Cargo)

```text
~/Desktop/project-repo/gemini-tts-rs/
├── Cargo.toml                  # workspace root
├── crates/
│   ├── tts-core/               # tipe request/response, config, history JSON, keyring auth, trait TtsBackend
│   ├── tts-api/                # implementasi Gemini API v1beta (gemini-3.8-flash-tts, WAV response)
│   └── tts-app/                # binary desktop egui/eframe + audio player rodio
└── docs/
    └── superpowers/specs/      # dokumen desain ini
```

Catatan desain dual-app (Fase 2):
- `tts-core` tidak bergantung pada `egui` atau `eframe`, sehingga bisa dipakai ulang langsung oleh companion app `gemini-tts-web` (mis. untuk shared config, daftar folder output `.wav`, dan riwayat).

## Sketsa Layout UI (Mirip AI Studio Generate Speech + Ala `ytm-rs`)

```text
+-----------------------------------------------------------------------+
| [gemini-tts-rs]   Mode: API Key [v]   Model: gemini-3.8-flash-tts [v] |
|                   [Open File] [Settings/Key] [Launch Web Companion*]  |
+-----------------------------------------+-----------------------------+
| SCRIPT / TRANSCRIPT                     | VOICE & STYLE               |
| (Quick tags: <short pause> <laugh> ...) | Mode: (•) Single ( ) Multi  |
|                                         | Voice: [Kore / Puck / ...]  |
| [Area editor teks verbatim              | Style Instruction:          |
|  bisa multi-baris, load dari .md/.txt]  | [e.g. calm documentary]     |
|                                         |                             |
|                                         | [    Generate Speech    ]   |
|-----------------------------------------|-----------------------------+
| HISTORY (lokal)                         | STATUS                      |
| - 22:50  vo_52.wav   [Play] [Save]      | Ready / Generating... / Err |
+-----------------------------------------+-----------------------------+
| [|> Play/Pause]  00:00 =====--- 00:42   Vol [====-]   [Export .wav]   |
+-----------------------------------------------------------------------+
```
`*` Tombol `Launch Web Companion` disiapkan sebagai hook opsional (membuka companion app Fase 2 jika terpasang, atau menampilkan pesan belum terpasang / fallback buka URL di browser default).

## Abstraksi Auth & Backend
- Trait `TtsBackend` di `tts-core`:
  - `async fn synthesize(&self, req: &TtsRequest) -> Result<TtsAudio, TtsError>`
  - `fn capabilities(&self) -> BackendCapabilities`
- `AuthMode` enum:
  - `ApiKey` (Fase 1 — disimpan di macOS Keychain via `keyring`, service `gemini-tts-rs`).
  - Placeholder desain untuk `OAuth2` (opsional masa depan di `tts-api`).
  - Companion `WebSession` (Fase 2 — app terpisah `gemini-tts-web`).

## Keputusan Teknis yang Diserahkan ke Implementer
- Pilihan tepat daftar *prebuilt voices* default yang dikirim Gemini API (dengan fallback input nama suara bebas jika API menambah suara baru).
- Skema warna gelap/terang default `egui` (gaya minimalis kontras tinggi terinspirasi AI Studio dark mode & `ytm-rs`).
- Format penyimpanan metadata riwayat lokal (`~/Library/Application Support/gemini-tts-rs/history.json` dan folder audio sementara).
