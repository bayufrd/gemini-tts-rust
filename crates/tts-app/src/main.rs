mod icons;
mod player;

use chrono::Utc;
use eframe::egui::{self, Color32, CornerRadius, Margin, RichText, Stroke, Vec2};
use player::NativePlayer;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Instant;
use tts_api::{fetch_models, fetch_voices, synthesize_speech, ApiError};
use tts_core::{
    default_languages, default_models, default_vocal_tags, default_voices, estimate_duration_secs,
    mask_api_key, sanitize_filename_slug, strip_vocal_tags, HistoryItem, LanguageOption,
    LocalStore, LogEntry, MacKeychainStore, ModelInfo, SecretStore, SpeakerMode, SpeakerTurn,
    TtsRequest, VoicePreset, KEYCHAIN_ACCOUNT, KEYCHAIN_FALLBACK_ACCOUNT, KEYCHAIN_SERVICE,
};
use uuid::Uuid;

// tasteskill v2: framed-sheet (warm light paper L-frame + elevated clean sheet)
const FRAME: Color32 = Color32::from_rgb(0xEE, 0xEB, 0xE3);     // L-frame warm paper
const SHEET: Color32 = Color32::from_rgb(0xFC, 0xFB, 0xF8);     // Elevated white sheet
const FIELD_BG: Color32 = Color32::from_rgb(0xF5, 0xF3, 0xED);  // Subtle quiet input step
const TRACK: Color32 = Color32::from_rgb(0xE4, 0xE0, 0xD6);     // Segmented track / hover
const HAIRLINE: Color32 = Color32::from_rgb(0xDC, 0xD7, 0xCC);  // Soft 1px rule
const INK: Color32 = Color32::from_rgb(0x1C, 0x1B, 0x18);       // Primary warm ink
const INK_2: Color32 = Color32::from_rgb(0x45, 0x42, 0x3B);     // Secondary ink
const MUTED: Color32 = Color32::from_rgb(0x75, 0x70, 0x66);     // Muted metadata
const ACCENT: Color32 = Color32::from_rgb(0x28, 0x59, 0x56);    // Single restrained slate-teal
const POSITIVE: Color32 = Color32::from_rgb(0x2B, 0x73, 0x4A);
const DANGER: Color32 = Color32::from_rgb(0xAE, 0x26, 0x1B);
const WAVE_IDLE: Color32 = Color32::from_rgb(0xD5, 0xD0, 0xC5);

const AISTUDIO_URL: &str =
    "https://aistudio.google.com/u/1/generate-speech?model=gemini-3.8-flash-tts&pli=1";

enum BgEvent {
    ModelsLoaded(Result<(Vec<ModelInfo>, &'static str, i64), String>),
    VoicesLoaded(Result<(Vec<VoicePreset>, &'static str, i64), String>),
    Generated(Result<(HistoryItem, &'static str, i64), String>),
    FileOpened(Option<(String, String)>),
    FolderPicked(Option<String>),
    SavedAs(Result<Option<String>, String>),
}

enum StatusKind {
    Neutral,
    Ok,
    Err,
}

struct GeminiTtsApp {
    store: LocalStore,
    primary_secret: MacKeychainStore,
    fallback_secret: MacKeychainStore,
    player: NativePlayer,

    tx: Sender<BgEvent>,
    rx: Receiver<BgEvent>,

    models: Vec<ModelInfo>,
    voices: Vec<VoicePreset>,
    languages: Vec<LanguageOption>,
    vocal_tags: Vec<&'static str>,
    history: Vec<HistoryItem>,
    logs: Vec<LogEntry>,

    primary_masked: Option<String>,
    fallback_masked: Option<String>,
    base_url: String,
    output_dir: String,

    mode: SpeakerMode,
    title_input: String,
    style_input: String,
    script_input: String,
    turns: Vec<SpeakerTurn>,
    selected_model: String,
    selected_voice: String,
    voice_search: String,
    selected_lang: String,
    voice_design: String,
    temperature: f32,
    output_format: String,
    seed_input: String,

    show_settings: bool,
    show_history: bool,
    show_logs: bool,
    new_primary_key: String,
    new_fallback_key: String,

    busy: bool,
    status_text: String,
    status_kind: StatusKind,
    current_history_id: Option<Uuid>,
}

fn is_retryable(err: &ApiError) -> bool {
    match err {
        ApiError::Network(_) => true,
        ApiError::Remote { status, .. } => matches!(*status, 401 | 403 | 429 | 500 | 502 | 503 | 504),
        _ => false,
    }
}

fn voices_cache_path(store: &LocalStore) -> PathBuf {
    store.data_dir().join("voices_cache.json")
}

fn load_cached_voices(store: &LocalStore) -> Option<Vec<VoicePreset>> {
    let raw = fs::read_to_string(voices_cache_path(store)).ok()?;
    let list: Vec<VoicePreset> = serde_json::from_str(&raw).ok()?;
    if list.is_empty() { None } else { Some(list) }
}

fn save_cached_voices(store: &LocalStore, voices: &[VoicePreset]) {
    if let Ok(json) = serde_json::to_string(voices) {
        let _ = fs::write(voices_cache_path(store), json);
    }
}

fn fmt_time(sec: f32) -> String {
    let s = sec.max(0.0).round() as u32;
    format!("{:02}:{:02}", s / 60, s % 60)
}

fn configure_warm_theme(ctx: &egui::Context) {
    if let Ok(font_bytes) = fs::read("/System/Library/Fonts/SFNS.ttf") {
        let mut fonts = egui::FontDefinitions::default();
        fonts.font_data.insert(
            "sfns".to_owned(),
            std::sync::Arc::new(egui::FontData::from_owned(font_bytes)),
        );
        if let Some(list) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
            list.insert(0, "sfns".to_owned());
        }
        ctx.set_fonts(fonts);
    }

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(11.0, 6.0);
    style.spacing.interact_size = Vec2::new(34.0, 30.0);
    style.spacing.slider_width = 210.0;
    ctx.set_style(style);

    let mut visuals = egui::Visuals::light();
    visuals.panel_fill = FRAME;
    visuals.window_fill = SHEET;
    visuals.faint_bg_color = FIELD_BG;
    visuals.extreme_bg_color = SHEET;
    visuals.override_text_color = Some(INK);
    visuals.window_stroke = Stroke::new(1.0_f32, HAIRLINE);
    visuals.window_corner_radius = CornerRadius::same(12);
    // Borderless quiet widgets (elevation by tone step, not border soup)
    visuals.widgets.noninteractive.bg_fill = SHEET;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, HAIRLINE);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, INK_2);
    visuals.widgets.inactive.bg_fill = SHEET;
    visuals.widgets.inactive.bg_stroke = Stroke::NONE;
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, INK_2);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(7);
    visuals.widgets.hovered.bg_fill = TRACK;
    visuals.widgets.hovered.bg_stroke = Stroke::NONE;
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, INK);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(7);
    visuals.widgets.active.bg_fill = TRACK;
    visuals.widgets.active.bg_stroke = Stroke::new(1.2_f32, ACCENT);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, INK);
    visuals.widgets.active.corner_radius = CornerRadius::same(7);
    visuals.selection.bg_fill = Color32::from_rgb(0xD6, 0xE3, 0xE2);
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    ctx.set_visuals(visuals);
}

fn segmented_mode(ui: &mut egui::Ui, mode: &mut SpeakerMode) {
    let track_h = 30.0;
    let opt_w = 88.0;
    let pad = 3.0;
    let total_w = opt_w * 2.0 + pad * 2.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(total_w, track_h), egui::Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(8), TRACK);

    for (idx, (label, val)) in [("Single", SpeakerMode::Single), ("Multi", SpeakerMode::Multi)]
        .into_iter()
        .enumerate()
    {
        let x = rect.left() + pad + idx as f32 * opt_w;
        let tab = egui::Rect::from_min_size(
            egui::pos2(x, rect.top() + pad),
            Vec2::new(opt_w, track_h - pad * 2.0),
        );
        let resp = ui.interact(tab, ui.id().with(("seg_mode", idx)), egui::Sense::click());
        let active = *mode == val;
        if active {
            ui.painter().rect_filled(tab, CornerRadius::same(6), SHEET);
        } else if resp.hovered() {
            ui.painter().rect_filled(tab, CornerRadius::same(6), Color32::from_rgb(0xEB, 0xE7, 0xDF));
        }
        let fg = if active { INK } else { MUTED };
        let font = egui::FontId::proportional(12.0);
        let galley = ui.painter().layout_no_wrap(label.to_string(), font, fg);
        let pos = tab.center() - galley.size() * 0.5;
        ui.painter().galley(pos, galley, fg);
        if resp.clicked() {
            *mode = val;
        }
    }
}

fn quiet_action_btn(ui: &mut egui::Ui, label: &str, fill: Color32, fg: Color32, height: f32) -> egui::Response {
    let font = egui::FontId::proportional(12.5);
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, fg);
    let size = Vec2::new(galley.size().x + 22.0, height);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let bg = if resp.hovered() {
        Color32::from_rgb(
            fill.r().saturating_sub(10),
            fill.g().saturating_sub(10),
            fill.b().saturating_sub(10),
        )
    } else {
        fill
    };
    ui.painter().rect_filled(rect, CornerRadius::same(7), bg);
    ui.painter()
        .galley(rect.center() - galley.size() * 0.5, galley, fg);
    resp
}

impl GeminiTtsApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        configure_warm_theme(&cc.egui_ctx);
        let store = LocalStore::default_mac().expect("Gagal membuat SQLite store lokal");
        let cfg = store.load_config();
        let kc_service = std::env::var("GEMINI_TTS_KEYCHAIN_SERVICE")
            .unwrap_or_else(|_| KEYCHAIN_SERVICE.to_string());
        let primary_secret = MacKeychainStore::new(kc_service.clone(), KEYCHAIN_ACCOUNT);
        let fallback_secret = MacKeychainStore::new(kc_service, KEYCHAIN_FALLBACK_ACCOUNT);

        let primary_masked = primary_secret.get_key().ok().flatten().as_deref().map(mask_api_key);
        let fallback_masked = fallback_secret.get_key().ok().flatten().as_deref().map(mask_api_key);
        let voices = load_cached_voices(&store).unwrap_or_else(default_voices);
        let history = store.list_history().unwrap_or_default();
        let logs = store.list_logs(100).unwrap_or_default();
        let models = default_models();
        let selected_model = if !cfg.default_model.is_empty() {
            cfg.default_model.clone()
        } else {
            models[0].id.clone()
        };

        let mut player = NativePlayer::default();
        let mut current_history_id = None;
        if let Some(first) = history.first() {
            let _ = player.load_and_play(
                &first.file_path,
                first.file_name.clone(),
                format!("{} · {}", first.model, first.voice_label),
                first.duration_secs,
                false,
            );
            current_history_id = Some(first.id);
        }

        let (tx, rx) = mpsc::channel();
        let has_key = primary_masked.is_some() || fallback_masked.is_some();
        let mut app = Self {
            store,
            primary_secret,
            fallback_secret,
            player,
            tx,
            rx,
            models,
            voices,
            languages: default_languages(),
            vocal_tags: default_vocal_tags(),
            history,
            logs,
            primary_masked,
            fallback_masked,
            base_url: cfg.base_url,
            output_dir: cfg.output_dir,
            mode: SpeakerMode::Single,
            title_input: String::new(),
            style_input: String::new(),
            script_input: String::new(),
            turns: vec![
                SpeakerTurn {
                    speaker: "Speaker 1".into(),
                    voice: "Kore".into(),
                    text: String::new(),
                },
                SpeakerTurn {
                    speaker: "Speaker 2".into(),
                    voice: "Charon".into(),
                    text: String::new(),
                },
            ],
            selected_model,
            selected_voice: "Kore".into(),
            voice_search: String::new(),
            selected_lang: "auto".into(),
            voice_design: String::new(),
            temperature: 1.0,
            output_format: "audio/wav".into(),
            seed_input: String::new(),
            show_settings: false,
            show_history: false,
            show_logs: false,
            new_primary_key: String::new(),
            new_fallback_key: String::new(),
            busy: false,
            status_text: if has_key {
                "Siap".into()
            } else {
                "Atur API Key terlebih dahulu".into()
            },
            status_kind: StatusKind::Neutral,
            current_history_id,
        };

        if has_key && app.voices.len() <= 20 {
            app.trigger_refresh_voices(true);
        }
        app
    }

    fn ordered_keys(&self) -> Vec<(&'static str, String)> {
        let mut keys = Vec::new();
        if let Ok(Some(k)) = self.primary_secret.get_key() {
            keys.push(("Primary", k));
        }
        if let Ok(Some(k)) = self.fallback_secret.get_key() {
            keys.push(("Fallback", k));
        }
        keys
    }

    fn refresh_key_status(&mut self) {
        self.primary_masked = self
            .primary_secret
            .get_key()
            .ok()
            .flatten()
            .as_deref()
            .map(mask_api_key);
        self.fallback_masked = self
            .fallback_secret
            .get_key()
            .ok()
            .flatten()
            .as_deref()
            .map(mask_api_key);
    }

    fn set_status(&mut self, msg: impl Into<String>, kind: StatusKind) {
        self.status_text = msg.into();
        self.status_kind = kind;
    }

    fn key_count(&self) -> usize {
        self.primary_masked.is_some() as usize + self.fallback_masked.is_some() as usize
    }

    fn selected_voice_desc(&self) -> String {
        if self.selected_voice == "custom" {
            return "Custom voice design prompt".to_string();
        }
        self.voices
            .iter()
            .find(|v| v.name == self.selected_voice)
            .map(|v| {
                let d = v.description.trim();
                if d.chars().count() > 82 {
                    let s: String = d.chars().take(79).collect();
                    format!("{s}…")
                } else {
                    d.to_string()
                }
            })
            .unwrap_or_else(|| "Prebuilt Gemini voice".to_string())
    }

    fn trigger_refresh_models(&mut self) {
        let keys = self.ordered_keys();
        if keys.is_empty() {
            self.set_status("API key belum diatur.", StatusKind::Err);
            return;
        }
        let base_url = self.base_url.clone();
        let tx = self.tx.clone();
        self.busy = true;
        self.set_status("Memuat model…", StatusKind::Neutral);
        std::thread::spawn(move || {
            let mut last_err = String::new();
            for (idx, (label, key)) in keys.iter().enumerate() {
                let t0 = Instant::now();
                match fetch_models(&base_url, key) {
                    Ok(models) => {
                        let _ = tx.send(BgEvent::ModelsLoaded(Ok((
                            models,
                            label,
                            t0.elapsed().as_millis() as i64,
                        ))));
                        return;
                    }
                    Err(e) => {
                        let retry = is_retryable(&e) && idx + 1 < keys.len();
                        last_err = format!("[{label}] {e}");
                        if !retry {
                            break;
                        }
                    }
                }
            }
            let _ = tx.send(BgEvent::ModelsLoaded(Err(last_err)));
        });
    }

    fn trigger_refresh_voices(&mut self, silent: bool) {
        let keys = self.ordered_keys();
        if keys.is_empty() {
            if !silent {
                self.set_status("API key belum diatur.", StatusKind::Err);
            }
            return;
        }
        let base_url = self.base_url.clone();
        let tx = self.tx.clone();
        if !silent {
            self.busy = true;
            self.set_status("Memuat katalog suara…", StatusKind::Neutral);
        }
        std::thread::spawn(move || {
            let mut last_err = String::new();
            for (idx, (label, key)) in keys.iter().enumerate() {
                let t0 = Instant::now();
                match fetch_voices(&base_url, key) {
                    Ok(voices) => {
                        let _ = tx.send(BgEvent::VoicesLoaded(Ok((
                            voices,
                            label,
                            t0.elapsed().as_millis() as i64,
                        ))));
                        return;
                    }
                    Err(e) => {
                        let retry = is_retryable(&e) && idx + 1 < keys.len();
                        last_err = format!("[{label}] {e}");
                        if !retry {
                            break;
                        }
                    }
                }
            }
            let _ = tx.send(BgEvent::VoicesLoaded(Err(last_err)));
        });
    }

    fn trigger_generate(&mut self) {
        let keys = self.ordered_keys();
        if keys.is_empty() {
            self.set_status("API key belum diatur.", StatusKind::Err);
            return;
        }
        let seed = self.seed_input.trim().parse::<i64>().ok();
        let req = TtsRequest {
            model: self.selected_model.clone(),
            mode: self.mode.clone(),
            title: if self.title_input.trim().is_empty() {
                None
            } else {
                Some(self.title_input.trim().to_string())
            },
            style_instructions: if self.style_input.trim().is_empty() {
                None
            } else {
                Some(self.style_input.trim().to_string())
            },
            text: self.script_input.clone(),
            voice: self.selected_voice.clone(),
            voice_design: if self.voice_design.trim().is_empty() {
                None
            } else {
                Some(self.voice_design.trim().to_string())
            },
            language_code: Some(self.selected_lang.clone()),
            turns: self.turns.clone(),
            temperature: self.temperature,
            output_format: self.output_format.clone(),
            seed,
        };
        if let Err(msg) = tts_core::validate_request(&req) {
            self.set_status(msg, StatusKind::Err);
            return;
        }

        let base_url = self.base_url.clone();
        let out_dir = PathBuf::from(&self.output_dir);
        let data_dir = self.store.data_dir().to_path_buf();
        let tx = self.tx.clone();
        self.busy = true;
        self.set_status("Menghasilkan audio…", StatusKind::Neutral);

        std::thread::spawn(move || {
            let store = match LocalStore::new(data_dir, out_dir) {
                Ok(s) => s,
                Err(e) => {
                    let _ = tx.send(BgEvent::Generated(Err(e.to_string())));
                    return;
                }
            };
            let mut last_err = String::new();
            for (idx, (label, key)) in keys.iter().enumerate() {
                let t0 = Instant::now();
                match synthesize_speech(&base_url, key, &req) {
                    Ok(audio) => {
                        let ms = t0.elapsed().as_millis() as i64;
                        let now = Utc::now();
                        let raw_preview = match req.mode {
                            SpeakerMode::Single => strip_vocal_tags(&req.text),
                            SpeakerMode::Multi => req
                                .turns
                                .iter()
                                .map(|t| format!("{}: {}", t.speaker, strip_vocal_tags(&t.text)))
                                .collect::<Vec<_>>()
                                .join(" / "),
                        };
                        let preview: String = raw_preview.chars().take(120).collect();
                        let title = req.title.clone().unwrap_or_else(|| {
                            let short: String = raw_preview.chars().take(36).collect();
                            if short.is_empty() { "Voice-over".into() } else { short }
                        });
                        let slug = sanitize_filename_slug(&title);
                        let file_name =
                            format!("{}_{}.{}", now.format("%Y%m%d_%H%M%S"), slug, audio.extension);
                        let voice_label = match req.mode {
                            SpeakerMode::Single => req.voice.clone(),
                            SpeakerMode::Multi => format!("{} speaker", req.turns.len()),
                        };
                        let mut item = HistoryItem {
                            id: Uuid::new_v4(),
                            title,
                            model: req.model.clone(),
                            mode: req.mode.clone(),
                            voice_label,
                            language_code: req.language_code.clone().unwrap_or_else(|| "auto".into()),
                            style_instructions: req.style_instructions.clone().unwrap_or_default(),
                            text_preview: preview,
                            file_name,
                            file_path: String::new(),
                            mime_type: audio.mime_type,
                            size_bytes: audio.bytes.len(),
                            duration_secs: audio.duration_secs,
                            created_at: now,
                        };
                        if let Err(e) = store.save_audio_and_record(&mut item, &audio.bytes) {
                            let _ = tx.send(BgEvent::Generated(Err(e.to_string())));
                            return;
                        }
                        store.log_event(
                            "info",
                            "generate",
                            Some(201),
                            Some(ms),
                            &format!("[{label}] {} ({:.1}s, {})", item.file_name, item.duration_secs, req.model),
                        );
                        let _ = tx.send(BgEvent::Generated(Ok((item, label, ms))));
                        return;
                    }
                    Err(e) => {
                        let ms = t0.elapsed().as_millis() as i64;
                        let retry = is_retryable(&e) && idx + 1 < keys.len();
                        store.log_event(
                            if retry { "warn" } else { "error" },
                            if retry { "generate_fallback" } else { "generate" },
                            None,
                            Some(ms),
                            &format!("[{label}] {e}"),
                        );
                        last_err = format!("[{label}] {e}");
                        if !retry {
                            break;
                        }
                    }
                }
            }
            let _ = tx.send(BgEvent::Generated(Err(last_err)));
        });
    }

    fn trigger_open_script(&self) {
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let out = Command::new("/usr/bin/osascript")
                .args([
                    "-e",
                    "POSIX path of (choose file with prompt \"Pilih naskah (.md / .txt)\")",
                ])
                .output();
            if let Ok(res) = out {
                if res.status.success() {
                    let path = String::from_utf8_lossy(&res.stdout).trim().to_string();
                    if let Ok(text) = fs::read_to_string(&path) {
                        let name = PathBuf::from(&path)
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or("naskah")
                            .to_string();
                        let _ = tx.send(BgEvent::FileOpened(Some((name, text))));
                        return;
                    }
                }
            }
            let _ = tx.send(BgEvent::FileOpened(None));
        });
    }

    fn trigger_pick_folder(&self) {
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let out = Command::new("/usr/bin/osascript")
                .args([
                    "-e",
                    "POSIX path of (choose folder with prompt \"Pilih folder output default gemini-tts-rs\")",
                ])
                .output();
            if let Ok(res) = out {
                if res.status.success() {
                    let path = String::from_utf8_lossy(&res.stdout)
                        .trim()
                        .trim_end_matches('/')
                        .to_string();
                    if !path.is_empty() {
                        let _ = tx.send(BgEvent::FolderPicked(Some(path)));
                        return;
                    }
                }
            }
            let _ = tx.send(BgEvent::FolderPicked(None));
        });
    }

    fn trigger_save_as(&self, src_path: String, default_name: String) {
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let clean = default_name.replace('"', "");
            let script = format!(
                "POSIX path of (choose file name with prompt \"Simpan audio WAV\" default name \"{clean}\")"
            );
            let out = Command::new("/usr/bin/osascript").args(["-e", &script]).output();
            match out {
                Ok(res) if res.status.success() => {
                    let mut dest = String::from_utf8_lossy(&res.stdout).trim().to_string();
                    if dest.is_empty() {
                        let _ = tx.send(BgEvent::SavedAs(Ok(None)));
                        return;
                    }
                    if !dest.to_ascii_lowercase().ends_with(".wav") {
                        dest.push_str(".wav");
                    }
                    match fs::copy(&src_path, &dest) {
                        Ok(_) => { let _ = tx.send(BgEvent::SavedAs(Ok(Some(dest)))); }
                        Err(e) => { let _ = tx.send(BgEvent::SavedAs(Err(e.to_string()))); }
                    }
                }
                _ => { let _ = tx.send(BgEvent::SavedAs(Ok(None))); }
            }
        });
    }

    fn drain_events(&mut self) {
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                BgEvent::ModelsLoaded(res) => {
                    self.busy = false;
                    match res {
                        Ok((models, label, ms)) => {
                            let count = models.len();
                            self.store.log_event(
                                "info",
                                "refresh_models",
                                Some(200),
                                Some(ms),
                                &format!("Loaded {count} TTS models ({label})"),
                            );
                            self.models = models;
                            self.set_status(format!("{count} model dimuat"), StatusKind::Ok);
                        }
                        Err(e) => self.set_status(e, StatusKind::Err),
                    }
                }
                BgEvent::VoicesLoaded(res) => {
                    self.busy = false;
                    match res {
                        Ok((voices, label, ms)) => {
                            let count = voices.len();
                            save_cached_voices(&self.store, &voices);
                            self.store.log_event(
                                "info",
                                "refresh_voices",
                                Some(200),
                                Some(ms),
                                &format!("Loaded {count} voices ({label})"),
                            );
                            self.voices = voices;
                            self.set_status(format!("{count} suara tersimpan"), StatusKind::Ok);
                        }
                        Err(e) => self.set_status(e, StatusKind::Err),
                    }
                }
                BgEvent::Generated(res) => {
                    self.busy = false;
                    match res {
                        Ok((item, label, _ms)) => {
                            let sub = format!("{} · {}", item.model, item.voice_label);
                            if let Err(e) = self.player.load_and_play(
                                &item.file_path,
                                item.file_name.clone(),
                                sub,
                                item.duration_secs,
                                true,
                            ) {
                                self.set_status(e, StatusKind::Err);
                            } else {
                                self.set_status(
                                    format!("Selesai · {} via {label}", fmt_time(item.duration_secs)),
                                    StatusKind::Ok,
                                );
                            }
                            self.current_history_id = Some(item.id);
                            self.history.insert(0, item);
                            self.logs = self.store.list_logs(100).unwrap_or_default();
                        }
                        Err(e) => {
                            self.logs = self.store.list_logs(100).unwrap_or_default();
                            self.set_status(e, StatusKind::Err);
                        }
                    }
                }
                BgEvent::FileOpened(Some((name, text))) => {
                    self.script_input = text;
                    if self.title_input.trim().is_empty() {
                        self.title_input = name.clone();
                    }
                    self.set_status(format!("Dimuat: {name}"), StatusKind::Ok);
                }
                BgEvent::FileOpened(None) => {}
                BgEvent::FolderPicked(Some(path)) => {
                    self.output_dir = path.clone();
                    let mut cfg = self.store.load_config();
                    cfg.output_dir = path.clone();
                    let _ = self.store.save_config(&cfg);
                    self.store.log_event("info", "pick_folder", Some(200), None, &path);
                    self.set_status("Folder default diperbarui", StatusKind::Ok);
                }
                BgEvent::FolderPicked(None) => {}
                BgEvent::SavedAs(Ok(Some(dest))) => {
                    self.store.log_event("info", "save_as", Some(200), None, &dest);
                    self.set_status("Audio tersimpan", StatusKind::Ok);
                }
                BgEvent::SavedAs(Ok(None)) => {}
                BgEvent::SavedAs(Err(e)) => self.set_status(e, StatusKind::Err),
            }
        }
    }

    fn save_settings(&mut self) {
        if !self.new_primary_key.trim().is_empty() {
            if let Err(e) = self.primary_secret.save_key(&self.new_primary_key) {
                self.set_status(e.to_string(), StatusKind::Err);
                return;
            }
            self.store
                .log_event("info", "save_key", Some(200), None, "Primary API key saved");
            self.new_primary_key.clear();
        }
        if !self.new_fallback_key.trim().is_empty() {
            if let Err(e) = self.fallback_secret.save_key(&self.new_fallback_key) {
                self.set_status(e.to_string(), StatusKind::Err);
                return;
            }
            self.store
                .log_event("info", "save_fallback_key", Some(200), None, "Fallback API key saved");
            self.new_fallback_key.clear();
        }
        let mut cfg = self.store.load_config();
        cfg.base_url = self.base_url.trim().trim_end_matches('/').to_string();
        cfg.output_dir = self.output_dir.trim().to_string();
        cfg.default_model = self.selected_model.clone();
        if let Err(e) = self.store.save_config(&cfg) {
            self.set_status(e.to_string(), StatusKind::Err);
            return;
        }
        self.refresh_key_status();
        self.show_settings = false;
        self.set_status("Pengaturan tersimpan", StatusKind::Ok);
    }

    fn draw_waveform(&self, ui: &mut egui::Ui, width: f32) {
        let height = 28.0;
        let (rect, _resp) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::hover());
        let painter = ui.painter_at(rect);
        let bars = 80usize;
        let progress = self.player.progress();
        let active_bars = (progress * bars as f32).round() as usize;
        let step = rect.width() / bars as f32;
        let bar_w = (step * 0.56).max(2.0);
        for i in 0..bars {
            let w = (i as f32 * 0.41).sin() * 0.34 + (i as f32 * 1.07).sin() * 0.24 + 0.46;
            let h = (w * 24.0).clamp(4.0, 24.0);
            let x = rect.left() + i as f32 * step;
            let y = rect.center().y - h * 0.5;
            let color = if i < active_bars { ACCENT } else { WAVE_IDLE };
            painter.rect_filled(
                egui::Rect::from_min_size(egui::pos2(x, y), Vec2::new(bar_w, h)),
                CornerRadius::same(2),
                color,
            );
        }
    }
}

impl eframe::App for GeminiTtsApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain_events();
        self.player.tick();
        if self.player.playing || self.busy {
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        }

        // 1. Minimal Top Bar sitting on L-frame (no harsh dividing border)
        egui::TopBottomPanel::top("topbar")
            .frame(
                egui::Frame::NONE
                    .fill(FRAME)
                    .inner_margin(Margin {
                        left: 18,
                        right: 18,
                        top: 12,
                        bottom: 8,
                    }),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let (mark_rect, _) =
                        ui.allocate_exact_size(Vec2::new(20.0, 18.0), egui::Sense::hover());
                    icons::paint_wave_mark(ui.painter(), mark_rect, ACCENT);
                    ui.add_space(2.0);
                    ui.label(RichText::new("gemini-tts-rs").size(15.0).strong().color(INK));

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let kc = self.key_count();
                        let key_label = match kc {
                            2 => "API Key (2)",
                            1 => "API Key",
                            _ => "Set API Key",
                        };
                        let dot = if kc > 0 { Some(POSITIVE) } else { Some(MUTED) };
                        if icons::topbar_pill_button(ui, key_label, dot, icons::paint_key).clicked() {
                            self.show_settings = true;
                        }
                        if icons::topbar_pill_button(ui, "Buka file", None, icons::paint_file)
                            .clicked()
                        {
                            self.trigger_open_script();
                        }
                        if icons::topbar_pill_button(ui, "Log", None, icons::paint_list).clicked() {
                            self.logs = self.store.list_logs(100).unwrap_or_default();
                            self.show_logs = true;
                        }
                        let hist_lbl = format!("Riwayat ({})", self.history.len());
                        if icons::topbar_pill_button(ui, &hist_lbl, None, icons::paint_clock)
                            .clicked()
                        {
                            self.history = self.store.list_history().unwrap_or_default();
                            self.show_history = true;
                        }
                    });
                });
            });

        // 2. Inset rounded floating Player Bar (matches sheet rhythm)
        egui::TopBottomPanel::bottom("player_wrap")
            .frame(
                egui::Frame::NONE
                    .fill(FRAME)
                    .inner_margin(Margin {
                        left: 14,
                        right: 14,
                        top: 8,
                        bottom: 14,
                    }),
            )
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(SHEET)
                    .corner_radius(CornerRadius::same(12))
                    .stroke(Stroke::new(1.0_f32, HAIRLINE))
                    .inner_margin(Margin::symmetric(18, 12))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.allocate_ui_with_layout(
                                Vec2::new(205.0, 36.0),
                                egui::Layout::top_down(egui::Align::Min),
                                |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&self.player.title)
                                                .strong()
                                                .size(12.5)
                                                .color(INK),
                                        )
                                        .truncate(),
                                    );
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&self.player.subtitle)
                                                .size(11.5)
                                                .color(MUTED),
                                        )
                                        .truncate(),
                                    );
                                },
                            );

                            ui.add_space(10.0);
                            let has_file = self.player.file_path.is_some();
                            let (pb_rect, pb_resp) =
                                ui.allocate_exact_size(Vec2::splat(36.0), egui::Sense::click());
                            let pb_fill = if !has_file {
                                WAVE_IDLE
                            } else if pb_resp.hovered() {
                                Color32::from_rgb(0x34, 0x32, 0x2C)
                            } else {
                                INK
                            };
                            ui.painter().circle_filled(pb_rect.center(), 18.0, pb_fill);
                            if self.player.playing {
                                icons::paint_pause(ui.painter(), pb_rect.shrink(7.0), SHEET);
                            } else {
                                icons::paint_play(ui.painter(), pb_rect.shrink(7.0), SHEET);
                            }
                            if pb_resp.clicked() && has_file {
                                if let Err(e) = self.player.toggle_play() {
                                    self.set_status(e, StatusKind::Err);
                                }
                            }

                            ui.label(
                                RichText::new(fmt_time(self.player.elapsed_secs()))
                                    .size(11.5)
                                    .color(MUTED)
                                    .monospace(),
                            );

                            let right_reserve = 250.0;
                            let wave_w = (ui.available_width() - right_reserve).max(120.0);
                            self.draw_waveform(ui, wave_w);

                            ui.label(
                                RichText::new(fmt_time(self.player.duration_secs))
                                    .size(11.5)
                                    .color(MUTED)
                                    .monospace(),
                            );

                            let mut speed = self.player.speed;
                            egui::ComboBox::from_id_salt("speed_combo")
                                .width(58.0)
                                .selected_text(format!("{speed:.2}x").trim_end_matches('0').to_string())
                                .show_ui(ui, |ui| {
                                    for s in [0.9f32, 1.0, 1.25, 1.5] {
                                        ui.selectable_value(&mut speed, s, format!("{s}x"));
                                    }
                                });
                            self.player.set_speed(speed);

                            if has_file {
                                if quiet_action_btn(ui, "Save As", FIELD_BG, INK_2, 30.0).clicked() {
                                    if let Some(path) = self.player.file_path.clone() {
                                        self.trigger_save_as(path, self.player.title.clone());
                                    }
                                }
                                if quiet_action_btn(ui, "Finder", FIELD_BG, INK_2, 30.0).clicked() {
                                    if let Some(path) = self.player.file_path.as_deref() {
                                        let _ =
                                            Command::new("/usr/bin/open").args(["-R", path]).spawn();
                                    }
                                }
                            }
                        });
                    });
            });

        // 3. Calm right inspector sitting directly on the L-frame (no competing box)
        egui::SidePanel::right("inspector")
            .exact_width(292.0)
            .resizable(false)
            .frame(
                egui::Frame::NONE
                    .fill(FRAME)
                    .inner_margin(Margin {
                        left: 6,
                        right: 16,
                        top: 6,
                        bottom: 4,
                    }),
            )
            .show(ctx, |ui| {
                // Anchor primary CTA cleanly at the bottom
                egui::TopBottomPanel::bottom("inspector_cta")
                    .frame(egui::Frame::NONE.fill(FRAME).inner_margin(Margin {
                        left: 0,
                        right: 0,
                        top: 10,
                        bottom: 0,
                    }))
                    .show_inside(ui, |ui| {
                        let btn_text = if self.busy {
                            "Menghasilkan audio…"
                        } else {
                            "Generate speech"
                        };
                        let resp = ui.add_enabled(
                            !self.busy,
                            egui::Button::new(
                                RichText::new(btn_text).strong().size(13.5).color(SHEET),
                            )
                            .fill(INK)
                            .corner_radius(CornerRadius::same(8))
                            .min_size(Vec2::new(ui.available_width(), 42.0)),
                        );
                        if resp.clicked() {
                            self.trigger_generate();
                        }
                        ui.add_space(6.0);
                        let st_color = match self.status_kind {
                            StatusKind::Ok => POSITIVE,
                            StatusKind::Err => DANGER,
                            StatusKind::Neutral => MUTED,
                        };
                        ui.vertical_centered(|ui| {
                            ui.label(RichText::new(&self.status_text).size(11.5).color(st_color));
                        });
                    });

                egui::ScrollArea::vertical().show(ui, |ui| {
                    // Model section
                    ui.label(RichText::new("Model").size(12.0).strong().color(INK_2));
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        egui::ComboBox::from_id_salt("model_combo")
                            .width(226.0)
                            .selected_text(&self.selected_model)
                            .show_ui(ui, |ui| {
                                for m in &self.models {
                                    ui.selectable_value(
                                        &mut self.selected_model,
                                        m.id.clone(),
                                        &m.id,
                                    );
                                }
                            });
                        if icons::icon_button(
                            ui,
                            Vec2::splat(30.0),
                            "Refresh model dari API",
                            icons::paint_refresh,
                        )
                        .clicked()
                        {
                            self.trigger_refresh_models();
                        }
                    });
                    ui.add_space(16.0);

                    // Voice section
                    if self.mode == SpeakerMode::Single {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Suara").size(12.0).strong().color(INK_2));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(
                                    RichText::new(format!("{} tersedia", self.voices.len()))
                                        .size(11.0)
                                        .color(MUTED),
                                );
                            });
                        });
                        ui.add_space(4.0);

                        // Active voice card
                        egui::Frame::NONE
                            .fill(SHEET)
                            .corner_radius(CornerRadius::same(10))
                            .stroke(Stroke::new(1.0_f32, HAIRLINE))
                            .inner_margin(Margin::same(12))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(&self.selected_voice)
                                            .strong()
                                            .size(13.5)
                                            .color(INK),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if icons::icon_button(
                                                ui,
                                                Vec2::splat(26.0),
                                                "Ambil semua suara (/v1beta/voices)",
                                                icons::paint_refresh,
                                            )
                                            .clicked()
                                            {
                                                self.trigger_refresh_voices(false);
                                            }
                                        },
                                    );
                                });
                                ui.add_space(2.0);
                                ui.label(
                                    RichText::new(self.selected_voice_desc())
                                        .size(11.5)
                                        .color(MUTED),
                                );
                                ui.add_space(8.0);
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.voice_search)
                                        .hint_text("Cari suara… (cth: mako, kore)")
                                        .margin(Margin::symmetric(9, 6))
                                        .desired_width(f32::INFINITY),
                                );
                                ui.add_space(6.0);
                                let q = self.voice_search.trim().to_ascii_lowercase();
                                egui::ComboBox::from_id_salt("voice_combo")
                                    .width(ui.available_width())
                                    .selected_text("Pilih dari katalog…")
                                    .show_ui(ui, |ui| {
                                        let mut shown = 0usize;
                                        for v in &self.voices {
                                            if !q.is_empty() {
                                                let hay = format!(
                                                    "{} {} {} {}",
                                                    v.name,
                                                    v.group,
                                                    v.description,
                                                    v.language_code.as_deref().unwrap_or("")
                                                )
                                                .to_ascii_lowercase();
                                                if !hay.contains(&q) {
                                                    continue;
                                                }
                                            }
                                            let label = if v.description.chars().count() > 38 {
                                                let s: String =
                                                    v.description.chars().take(36).collect();
                                                format!("{} — {}…", v.name, s)
                                            } else {
                                                format!("{} — {}", v.name, v.description)
                                            };
                                            ui.selectable_value(
                                                &mut self.selected_voice,
                                                v.name.clone(),
                                                label,
                                            );
                                            shown += 1;
                                            if shown >= 150 {
                                                break;
                                            }
                                        }
                                        ui.selectable_value(
                                            &mut self.selected_voice,
                                            "custom".to_string(),
                                            "Custom (Voice design)",
                                        );
                                    });
                            });
                        ui.add_space(16.0);
                    }

                    // Language
                    ui.label(RichText::new("Bahasa").size(12.0).strong().color(INK_2));
                    ui.add_space(4.0);
                    let lang_label = self
                        .languages
                        .iter()
                        .find(|l| l.code == self.selected_lang)
                        .map(|l| l.label.clone())
                        .unwrap_or_else(|| self.selected_lang.clone());
                    egui::ComboBox::from_id_salt("lang_combo")
                        .width(264.0)
                        .selected_text(lang_label)
                        .show_ui(ui, |ui| {
                            for l in &self.languages {
                                ui.selectable_value(
                                    &mut self.selected_lang,
                                    l.code.clone(),
                                    &l.label,
                                );
                            }
                        });
                    ui.add_space(16.0);

                    // Collapsible Advanced
                    egui::CollapsingHeader::new(
                        RichText::new("Pengaturan lanjutan").size(12.0).color(MUTED),
                    )
                    .default_open(false)
                    .show(ui, |ui| {
                        ui.add_space(4.0);
                        ui.label(RichText::new("Voice design").size(11.5).color(MUTED));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.voice_design)
                                .hint_text("pria 35 thn, tenang")
                                .margin(Margin::symmetric(9, 6))
                                .desired_width(f32::INFINITY),
                        );
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(format!("Temperature  {:.1}", self.temperature))
                                .size(11.5)
                                .color(MUTED),
                        );
                        ui.add(egui::Slider::new(&mut self.temperature, 0.0..=2.0).step_by(0.1));
                        ui.add_space(8.0);
                        ui.label(RichText::new("Seed").size(11.5).color(MUTED));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.seed_input)
                                .hint_text("Acak jika kosong")
                                .margin(Margin::symmetric(9, 6))
                                .desired_width(f32::INFINITY),
                        );
                    });
                });
            });

        // 4. Main Elevated White Sheet (the hero workspace)
        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(FRAME)
                    .inner_margin(Margin {
                        left: 14,
                        right: 10,
                        top: 2,
                        bottom: 4,
                    }),
            )
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(SHEET)
                    .corner_radius(CornerRadius::same(12))
                    .stroke(Stroke::new(1.0_f32, HAIRLINE))
                    .inner_margin(Margin {
                        left: 28,
                        right: 28,
                        top: 22,
                        bottom: 18,
                    })
                    .show(ui, |ui| {
                        // Document title row + custom segmented mode toggle
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.title_input)
                                    .frame(false)
                                    .font(egui::FontId::proportional(21.0))
                                    .text_color(INK)
                                    .hint_text("Judul naskah…")
                                    .desired_width((ui.available_width() - 196.0).max(160.0)),
                            );
                            segmented_mode(ui, &mut self.mode);
                        });

                        // Quiet metadata line
                        let est = estimate_duration_secs(&self.script_input);
                        let meta_line = match self.mode {
                            SpeakerMode::Single => format!(
                                "Single speaker  ·  {} karakter  ·  ~{:.0} dtk",
                                self.script_input.chars().count(),
                                est
                            ),
                            SpeakerMode::Multi => {
                                format!("Multi-speaker  ·  {} dialog", self.turns.len())
                            }
                        };
                        ui.label(RichText::new(meta_line).size(12.0).color(MUTED));

                        ui.add_space(12.0);

                        // Subtle horizontal hairline separating header from editor
                        let (line_rect, _) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 1.0),
                            egui::Sense::hover(),
                        );
                        ui.painter().rect_filled(line_rect, 0.0, HAIRLINE);

                        ui.add_space(10.0);

                        // Style / Gaya bicara (sent via speech_metadata.style)
                        egui::Frame::NONE
                            .fill(FIELD_BG)
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(12, 8))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("Style").size(11.5).strong().color(MUTED),
                                    );
                                    ui.add_space(4.0);
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.style_input)
                                            .frame(false)
                                            .font(egui::FontId::proportional(13.0))
                                            .text_color(INK_2)
                                            .hint_text("Gaya bicara (cth: narator dokumenter hangat, tenang, artikulasi jelas)…")
                                            .desired_width(f32::INFINITY),
                                    );
                                });
                            });

                        ui.add_space(10.0);

                        // Vocal tag chips (quiet borderless warm pills)
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                            for tag in &self.vocal_tags {
                                let chip = ui.add(
                                    egui::Button::new(
                                        RichText::new(*tag)
                                            .size(11.0)
                                            .color(INK_2)
                                            .monospace(),
                                    )
                                    .fill(FIELD_BG)
                                    .stroke(Stroke::NONE)
                                    .corner_radius(CornerRadius::same(5)),
                                );
                                if chip.clicked() {
                                    if self.mode == SpeakerMode::Single {
                                        if !self.script_input.is_empty()
                                            && !self.script_input.ends_with(' ')
                                            && !self.script_input.ends_with('\n')
                                        {
                                            self.script_input.push(' ');
                                        }
                                        self.script_input.push_str(tag);
                                        self.script_input.push(' ');
                                    } else if let Some(first) = self.turns.first_mut() {
                                        if !first.text.is_empty() && !first.text.ends_with(' ') {
                                            first.text.push(' ');
                                        }
                                        first.text.push_str(tag);
                                        first.text.push(' ');
                                    }
                                }
                            }
                        });

                        ui.add_space(12.0);

                        match self.mode {
                            SpeakerMode::Single => {
                                egui::ScrollArea::vertical().show(ui, |ui| {
                                    let min_rows = (ui.available_height() / 24.0).max(12.0) as usize;
                                    ui.add(
                                        egui::TextEdit::multiline(&mut self.script_input)
                                            .frame(false)
                                            .font(egui::FontId::proportional(15.5))
                                            .text_color(INK)
                                            .hint_text("Mulai tulis atau tempel naskah voice-over di sini…")
                                            .desired_width(f32::INFINITY)
                                            .desired_rows(min_rows),
                                    );
                                });
                            }
                            SpeakerMode::Multi => {
                                egui::ScrollArea::vertical().show(ui, |ui| {
                                    let mut remove_idx = None;
                                    let len = self.turns.len();
                                    for (i, turn) in self.turns.iter_mut().enumerate() {
                                        egui::Frame::NONE
                                            .fill(FIELD_BG)
                                            .corner_radius(CornerRadius::same(10))
                                            .inner_margin(Margin::same(14))
                                            .show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    ui.label(
                                                        RichText::new(&turn.speaker)
                                                            .strong()
                                                            .color(INK),
                                                    );
                                                    egui::ComboBox::from_id_salt(("turn_voice", i))
                                                        .width(200.0)
                                                        .selected_text(&turn.voice)
                                                        .show_ui(ui, |ui| {
                                                            for v in self.voices.iter().take(120) {
                                                                ui.selectable_value(
                                                                    &mut turn.voice,
                                                                    v.name.clone(),
                                                                    &v.name,
                                                                );
                                                            }
                                                        });
                                                    if len > 1 && ui.button("Hapus").clicked() {
                                                        remove_idx = Some(i);
                                                    }
                                                });
                                                ui.add_space(6.0);
                                                ui.add(
                                                    egui::TextEdit::multiline(&mut turn.text)
                                                        .frame(false)
                                                        .font(egui::FontId::proportional(14.5))
                                                        .hint_text(format!(
                                                            "Dialog {}…",
                                                            turn.speaker
                                                        ))
                                                        .desired_width(f32::INFINITY)
                                                        .desired_rows(2),
                                                );
                                            });
                                        ui.add_space(10.0);
                                    }
                                    if let Some(i) = remove_idx {
                                        self.turns.remove(i);
                                    }
                                    if quiet_action_btn(
                                        ui,
                                        "+ Tambah dialog",
                                        FIELD_BG,
                                        INK_2,
                                        32.0,
                                    )
                                    .clicked()
                                    {
                                        let n = self.turns.len() + 1;
                                        let v = self
                                            .voices
                                            .get(n % self.voices.len().max(1))
                                            .map(|x| x.name.clone())
                                            .unwrap_or_else(|| "Kore".into());
                                        self.turns.push(SpeakerTurn {
                                            speaker: format!("Speaker {n}"),
                                            voice: v,
                                            text: String::new(),
                                        });
                                    }
                                });
                            }
                        }
                    });
            });

        // Settings Modal
        if self.show_settings {
            let mut open = self.show_settings;
            egui::Window::new("Koneksi & API Key")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .default_width(450.0)
                .show(ctx, |ui| {
                    ui.label(
                        RichText::new(format!(
                            "Keychain macOS  ·  SQLite: {}",
                            self.store.db_path().display()
                        ))
                        .size(11.5)
                        .color(MUTED),
                    );
                    ui.add_space(12.0);

                    ui.label(
                        RichText::new(format!(
                            "API Key Utama (Akun 1)  ·  {}",
                            self.primary_masked.as_deref().unwrap_or("Belum diatur")
                        ))
                        .strong()
                        .size(12.0),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_primary_key)
                            .password(true)
                            .hint_text("Tempel key baru untuk mengganti…")
                            .margin(Margin::symmetric(10, 7))
                            .desired_width(f32::INFINITY),
                    );
                    ui.add_space(10.0);

                    ui.label(
                        RichText::new(format!(
                            "API Key Fallback (Akun 2)  ·  {}",
                            self.fallback_masked.as_deref().unwrap_or("Opsional")
                        ))
                        .strong()
                        .size(12.0),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_fallback_key)
                            .password(true)
                            .hint_text("Dipakai otomatis jika Akun 1 limit / error")
                            .margin(Margin::symmetric(10, 7))
                            .desired_width(f32::INFINITY),
                    );
                    ui.add_space(12.0);

                    ui.label(RichText::new("Folder output default").strong().size(12.0));
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.output_dir)
                                .margin(Margin::symmetric(10, 7))
                                .desired_width(340.0),
                        );
                        if quiet_action_btn(ui, "Pilih…", FIELD_BG, INK_2, 32.0).clicked() {
                            self.trigger_pick_folder();
                        }
                    });
                    ui.add_space(10.0);

                    ui.label(RichText::new("Base URL").strong().size(12.0));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.base_url)
                            .margin(Margin::symmetric(10, 7))
                            .desired_width(f32::INFINITY),
                    );
                    ui.add_space(14.0);

                    ui.horizontal(|ui| {
                        if quiet_action_btn(ui, "Buka AI Studio Web", FIELD_BG, INK_2, 32.0)
                            .clicked()
                        {
                            let _ = Command::new("/usr/bin/open").arg(AISTUDIO_URL).spawn();
                        }
                        if quiet_action_btn(ui, "Hapus Fallback", FIELD_BG, DANGER, 32.0).clicked()
                        {
                            let _ = self.fallback_secret.delete_key();
                            self.refresh_key_status();
                            self.set_status("Fallback key dihapus", StatusKind::Neutral);
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if quiet_action_btn(ui, "Simpan", INK, SHEET, 32.0).clicked() {
                                self.save_settings();
                            }
                        });
                    });
                });
            if !open {
                self.show_settings = false;
            }
        }

        // History Modal
        if self.show_history {
            let mut open = self.show_history;
            let mut action_play: Option<HistoryItem> = None;
            let mut action_del: Option<Uuid> = None;
            let mut action_save: Option<(String, String)> = None;
            egui::Window::new("Riwayat audio")
                .open(&mut open)
                .collapsible(false)
                .default_width(540.0)
                .default_height(380.0)
                .show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        if self.history.is_empty() {
                            ui.label(RichText::new("Belum ada audio tersimpan.").color(MUTED));
                        }
                        for item in &self.history {
                            egui::Frame::NONE
                                .fill(FIELD_BG)
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::same(12))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            ui.label(RichText::new(&item.title).strong().size(13.0));
                                            ui.label(
                                                RichText::new(format!(
                                                    "{}  ·  {}  ·  {}",
                                                    item.voice_label,
                                                    fmt_time(item.duration_secs),
                                                    item.model
                                                ))
                                                .size(11.5)
                                                .color(MUTED),
                                            );
                                        });
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if quiet_action_btn(ui, "Hapus", SHEET, DANGER, 28.0)
                                                    .clicked()
                                                {
                                                    action_del = Some(item.id);
                                                }
                                                if quiet_action_btn(ui, "Save As", SHEET, INK_2, 28.0)
                                                    .clicked()
                                                {
                                                    action_save = Some((
                                                        item.file_path.clone(),
                                                        item.file_name.clone(),
                                                    ));
                                                }
                                                if quiet_action_btn(ui, "Putar", INK, SHEET, 28.0)
                                                    .clicked()
                                                {
                                                    action_play = Some(item.clone());
                                                }
                                            },
                                        );
                                    });
                                });
                            ui.add_space(6.0);
                        }
                    });
                });
            if let Some(item) = action_play {
                let _ = self.player.load_and_play(
                    &item.file_path,
                    item.file_name.clone(),
                    format!("{} · {}", item.model, item.voice_label),
                    item.duration_secs,
                    true,
                );
                self.current_history_id = Some(item.id);
                self.show_history = false;
            }
            if let Some((path, name)) = action_save {
                self.trigger_save_as(path, name);
            }
            if let Some(id) = action_del {
                let _ = self.store.delete_history(id);
                self.history.retain(|h| h.id != id);
            }
            if !open {
                self.show_history = false;
            }
        }

        // Logs Modal
        if self.show_logs {
            let mut open = self.show_logs;
            egui::Window::new("Log SQLite")
                .open(&mut open)
                .collapsible(false)
                .default_width(560.0)
                .default_height(380.0)
                .show(ctx, |ui| {
                    if quiet_action_btn(ui, "Refresh", FIELD_BG, INK_2, 28.0).clicked() {
                        self.logs = self.store.list_logs(100).unwrap_or_default();
                    }
                    ui.add_space(8.0);
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        for l in &self.logs {
                            let color = match l.level.as_str() {
                                "error" => DANGER,
                                "warn" => Color32::from_rgb(0x9A, 0x67, 0x00),
                                _ => INK_2,
                            };
                            let ms = l
                                .duration_ms
                                .map(|m| format!(" · {m}ms"))
                                .unwrap_or_default();
                            let code = l
                                .status_code
                                .map(|c| format!(" · {c}"))
                                .unwrap_or_default();
                            ui.label(
                                RichText::new(format!(
                                    "[{}] {}{}{}",
                                    l.level.to_ascii_uppercase(),
                                    l.action,
                                    code,
                                    ms
                                ))
                                .strong()
                                .size(11.5)
                                .color(color),
                            );
                            ui.label(RichText::new(&l.detail).size(11.5).color(MUTED));
                            ui.add_space(4.0);
                        }
                    });
                });
            if !open {
                self.show_logs = false;
            }
        }
    }
}

fn load_app_icon() -> egui::IconData {
    let bytes = include_bytes!("../../../assets/AppIcon.png");
    let img = image::load_from_memory(bytes)
        .expect("Failed to decode embedded AppIcon.png")
        .into_rgba8();
    let (width, height) = img.dimensions();
    egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("gemini-tts-rs")
            .with_icon(load_app_icon())
            .with_inner_size([1140.0, 740.0])
            .with_min_inner_size([880.0, 580.0]),
        ..Default::default()
    };
    eframe::run_native(
        "gemini-tts-rs",
        options,
        Box::new(|cc| Ok(Box::new(GeminiTtsApp::new(cc)))),
    )
}
