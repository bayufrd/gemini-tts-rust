use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const DEFAULT_BASE_URL: &str = "https://generativelanguage.googleapis.com/v1beta";
pub const DEFAULT_MODEL: &str = "gemini-3.8-flash-tts";
pub const KEYCHAIN_SERVICE: &str = "gemini-tts-rs";
pub const KEYCHAIN_ACCOUNT: &str = "gemini-api-key";
pub const KEYCHAIN_FALLBACK_ACCOUNT: &str = "gemini-api-key-2";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AuthMode {
    ApiKey,
    WebCompanion,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SpeakerMode {
    Single,
    Multi,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelInfo {
    pub id: String,
    pub display_name: String,
    pub description: String,
    pub source: String, // "builtin" or "api"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoicePreset {
    pub name: String,
    pub group: String,
    pub description: String,
    #[serde(default)]
    pub language_code: Option<String>,
    #[serde(default)]
    pub gender: Option<String>,
    #[serde(default)]
    pub accent: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LanguageOption {
    pub code: String,
    pub label: String,
    pub group: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpeakerTurn {
    pub speaker: String,
    pub voice: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TtsRequest {
    pub model: String,
    pub mode: SpeakerMode,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub style_instructions: Option<String>,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub voice: String,
    #[serde(default)]
    pub voice_design: Option<String>,
    #[serde(default)]
    pub language_code: Option<String>,
    #[serde(default)]
    pub turns: Vec<SpeakerTurn>,
    #[serde(default = "default_temperature")]
    pub temperature: f32,
    #[serde(default = "default_output_format")]
    pub output_format: String,
    #[serde(default)]
    pub seed: Option<i64>,
}

fn default_temperature() -> f32 {
    1.0
}

fn default_output_format() -> String {
    "audio/wav".to_string()
}

#[derive(Debug, Clone)]
pub struct TtsAudio {
    pub bytes: Vec<u8>,
    pub mime_type: String,
    pub extension: String,
    pub duration_secs: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryItem {
    pub id: Uuid,
    pub title: String,
    pub model: String,
    pub mode: SpeakerMode,
    pub voice_label: String,
    pub language_code: String,
    pub style_instructions: String,
    pub text_preview: String,
    pub file_name: String,
    pub file_path: String,
    pub mime_type: String,
    pub size_bytes: usize,
    pub duration_secs: f32,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogEntry {
    pub id: i64,
    pub created_at: String,
    pub level: String,
    pub action: String,
    #[serde(default)]
    pub status_code: Option<i64>,
    #[serde(default)]
    pub duration_ms: Option<i64>,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeyStatus {
    pub configured: bool,
    pub masked: Option<String>,
    #[serde(default)]
    pub fallback_configured: bool,
    #[serde(default)]
    pub fallback_masked: Option<String>,
    pub backend: String,
    pub base_url: String,
    pub output_dir: String,
    pub db_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub base_url: String,
    pub default_model: String,
    pub output_dir: String,
}

impl Default for AppConfig {
    fn default() -> Self {
        let base_url = std::env::var("GEMINI_API_BASE")
            .unwrap_or_else(|_| DEFAULT_BASE_URL.to_string());
        let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
        Self {
            base_url,
            default_model: DEFAULT_MODEL.to_string(),
            output_dir: format!("{home}/Music/gemini-tts"),
        }
    }
}

pub fn default_models() -> Vec<ModelInfo> {
    vec![
        ModelInfo {
            id: "gemini-3.8-flash-tts".to_string(),
            display_name: "Gemini 3.8 Flash TTS".to_string(),
            description: "Kualitas tinggi, ekspresi vokal & multi-speaker".to_string(),
            source: "builtin".to_string(),
        },
        ModelInfo {
            id: "gemini-3.8-flash-lite-tts".to_string(),
            display_name: "Gemini 3.8 Flash-Lite TTS".to_string(),
            description: "Cepat & hemat untuk render massal".to_string(),
            source: "builtin".to_string(),
        },
    ]
}

pub fn default_voices() -> Vec<VoicePreset> {
    let v = |name: &str, group: &str, desc: &str| VoicePreset {
        name: name.into(),
        group: group.into(),
        description: desc.into(),
        language_code: Some("en-US".into()),
        gender: None,
        accent: None,
    };
    vec![
        v("Kore", "Narasi", "Warm & clear"),
        v("Charon", "Narasi", "Deep documentary"),
        v("Aoede", "Narasi", "Soft storytelling"),
        v("Orus", "Narasi", "Calm baritone"),
        v("Puck", "Percakapan", "Energetic & friendly"),
        v("Zephyr", "Percakapan", "Bright conversational"),
        v("Leda", "Percakapan", "Gentle youthful"),
        v("Fenrir", "Percakapan", "Bold & authoritative"),
        v("en-us-mako", "Host & Edu", "Mako — Energetic, colorful instructional host"),
        v("Enceladus", "Karakter", "Breathy calm"),
        v("Iapetus", "Karakter", "Clear steady"),
        v("Umbriel", "Karakter", "Easy-going"),
        v("Algieba", "Karakter", "Smooth"),
    ]
}

pub fn default_languages() -> Vec<LanguageOption> {
    vec![
        LanguageOption { code: "auto".into(), label: "Auto-detect (130+ bahasa)".into(), group: "Default".into() },
        LanguageOption { code: "id-ID".into(), label: "Indonesian (id-ID)".into(), group: "Nusantara & Asia Tenggara".into() },
        LanguageOption { code: "jv-ID".into(), label: "Javanese (jv-ID)".into(), group: "Nusantara & Asia Tenggara".into() },
        LanguageOption { code: "su-ID".into(), label: "Sundanese (su-ID)".into(), group: "Nusantara & Asia Tenggara".into() },
        LanguageOption { code: "ms-MY".into(), label: "Malay (ms-MY)".into(), group: "Nusantara & Asia Tenggara".into() },
        LanguageOption { code: "fil-PH".into(), label: "Filipino (fil-PH)".into(), group: "Nusantara & Asia Tenggara".into() },
        LanguageOption { code: "vi-VN".into(), label: "Vietnamese (vi-VN)".into(), group: "Nusantara & Asia Tenggara".into() },
        LanguageOption { code: "th-TH".into(), label: "Thai (th-TH)".into(), group: "Nusantara & Asia Tenggara".into() },
        LanguageOption { code: "en-US".into(), label: "English — US (en-US)".into(), group: "Internasional".into() },
        LanguageOption { code: "en-GB".into(), label: "English — UK (en-GB)".into(), group: "Internasional".into() },
        LanguageOption { code: "en-AU".into(), label: "English — Australia (en-AU)".into(), group: "Internasional".into() },
        LanguageOption { code: "ja-JP".into(), label: "Japanese (ja-JP)".into(), group: "Internasional".into() },
        LanguageOption { code: "ko-KR".into(), label: "Korean (ko-KR)".into(), group: "Internasional".into() },
        LanguageOption { code: "zh-CN".into(), label: "Mandarin (zh-CN)".into(), group: "Internasional".into() },
        LanguageOption { code: "ar-SA".into(), label: "Arabic (ar-SA)".into(), group: "Internasional".into() },
        LanguageOption { code: "fr-FR".into(), label: "French (fr-FR)".into(), group: "Internasional".into() },
        LanguageOption { code: "de-DE".into(), label: "German (de-DE)".into(), group: "Internasional".into() },
        LanguageOption { code: "es-ES".into(), label: "Spanish (es-ES)".into(), group: "Internasional".into() },
    ]
}

pub fn default_vocal_tags() -> Vec<&'static str> {
    vec![
        "<short pause>",
        "<long pause>",
        "<breath>",
        "<laugh>",
        "<chuckle>",
        "<sigh>",
        "<gasp>",
        "<whisper>",
        "<cough>",
    ]
}

pub fn strip_vocal_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_tag = false;
    for ch in input.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn estimate_duration_secs(text: &str) -> f32 {
    let clean = strip_vocal_tags(text);
    if clean.is_empty() {
        return 0.0;
    }
    (clean.chars().count() as f32 / 14.0).max(1.0)
}

pub fn validate_request(req: &TtsRequest) -> Result<(), String> {
    if req.model.trim().is_empty() {
        return Err("Model tidak boleh kosong.".to_string());
    }
    if !(0.0..=2.0).contains(&req.temperature) {
        return Err("Temperature harus di antara 0.0 dan 2.0.".to_string());
    }
    match req.mode {
        SpeakerMode::Single => {
            if req.text.trim().is_empty() {
                return Err("Teks naskah tidak boleh kosong.".to_string());
            }
            if req.voice.trim().is_empty()
                && req
                    .voice_design
                    .as_deref()
                    .map(str::trim)
                    .unwrap_or("")
                    .is_empty()
            {
                return Err("Pilih preset suara atau isi voice design.".to_string());
            }
        }
        SpeakerMode::Multi => {
            if req.turns.is_empty() {
                return Err("Tambahkan minimal 1 dialog speaker.".to_string());
            }
            let has_text = req.turns.iter().any(|t| !t.text.trim().is_empty());
            if !has_text {
                return Err("Isi minimal 1 teks dialog.".to_string());
            }
        }
    }
    Ok(())
}
