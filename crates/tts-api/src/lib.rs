use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::Write;
use std::process::{Command, Stdio};
use thiserror::Error;
use tts_core::{
    default_models, is_wav, wav_duration_secs, wrap_pcm_l16_to_wav, ModelInfo, SpeakerMode,
    TtsAudio, TtsRequest, VoicePreset,
};

#[derive(Debug, Error)]
pub enum ApiError {
    #[error("API key belum diatur. Buka tombol API Key di kanan atas.")]
    MissingApiKey,
    #[error("Request tidak valid: {0}")]
    Validation(String),
    #[error("Gagal menghubungi Gemini API: {0}")]
    Network(String),
    #[error("Gemini API error ({status}): {message}")]
    Remote { status: u16, message: String },
    #[error("Respons API tidak bisa diparse: {0}")]
    Parse(String),
}

pub fn build_generate_payload(req: &TtsRequest) -> Value {
    let text_body = match req.mode {
        SpeakerMode::Single => req.text.clone(),
        SpeakerMode::Multi => req
            .turns
            .iter()
            .filter(|t| !t.text.trim().is_empty())
            .map(|t| format!("{}: {}", t.speaker.trim(), t.text.trim()))
            .collect::<Vec<_>>()
            .join("\n"),
    };

    let speech_config = match req.mode {
        SpeakerMode::Single => {
            let mut voice_cfg = json!({});
            if !req.voice.trim().is_empty() && req.voice.trim() != "custom" {
                voice_cfg["prebuiltVoiceConfig"] = json!({
                    "voiceName": req.voice.trim()
                });
            }
            if let Some(design) = req.voice_design.as_deref().map(str::trim) {
                if !design.is_empty() {
                    voice_cfg["voiceDescription"] = json!(design);
                }
            }
            let mut sc = json!({
                "voiceConfig": voice_cfg
            });
            if let Some(lang) = req.language_code.as_deref().map(str::trim) {
                if !lang.is_empty() && lang != "auto" {
                    sc["languageCode"] = json!(lang);
                }
            }
            sc
        }
        SpeakerMode::Multi => {
            let mut seen = BTreeMap::new();
            for turn in &req.turns {
                let spk = turn.speaker.trim();
                let voice = turn.voice.trim();
                if !spk.is_empty() && !voice.is_empty() {
                    seen.entry(spk.to_string()).or_insert_with(|| voice.to_string());
                }
            }
            let speaker_voice_configs: Vec<Value> = seen
                .into_iter()
                .map(|(speaker, voice)| {
                    json!({
                        "speaker": speaker,
                        "voiceConfig": {
                            "prebuiltVoiceConfig": {
                                "voiceName": voice
                            }
                        }
                    })
                })
                .collect();
            let mut sc = json!({
                "multiSpeakerVoiceConfig": {
                    "speakerVoiceConfigs": speaker_voice_configs
                }
            });
            if let Some(lang) = req.language_code.as_deref().map(str::trim) {
                if !lang.is_empty() && lang != "auto" {
                    sc["languageCode"] = json!(lang);
                }
            }
            sc
        }
    };

    let mut generation_config = json!({
        "responseModalities": ["AUDIO"],
        "temperature": req.temperature,
        "speechConfig": speech_config
    });

    if let Some(seed) = req.seed {
        generation_config["seed"] = json!(seed);
    }

    let mut part = json!({
        "text": text_body
    });
    if let Some(style) = req.style_instructions.as_deref().map(str::trim) {
        if !style.is_empty() {
            part["speech_metadata"] = json!({
                "style": style
            });
        }
    }

    json!({
        "contents": [{
            "role": "user",
            "parts": [part]
        }],
        "generationConfig": generation_config
    })
}

pub fn parse_generate_response(raw_json: &str, requested_format: &str) -> Result<TtsAudio, ApiError> {
    let v: Value = serde_json::from_str(raw_json)
        .map_err(|e| ApiError::Parse(format!("JSON tidak valid: {e}")))?;

    if let Some(err_obj) = v.get("error") {
        let status = err_obj
            .get("code")
            .and_then(|c| c.as_u64())
            .unwrap_or(500) as u16;
        let message = err_obj
            .get("message")
            .and_then(|m| m.as_str())
            .unwrap_or("Unknown API error")
            .to_string();
        return Err(ApiError::Remote { status, message });
    }

    let parts = v
        .get("candidates")
        .and_then(|c| c.as_array())
        .and_then(|arr| arr.first())
        .and_then(|cand| cand.get("content"))
        .and_then(|content| content.get("parts"))
        .and_then(|p| p.as_array())
        .ok_or_else(|| ApiError::Parse("Tidak ada candidates/parts di respons API.".into()))?;

    for part in parts {
        if let Some(inline) = part.get("inlineData").or_else(|| part.get("inline_data")) {
            let b64 = inline
                .get("data")
                .and_then(|d| d.as_str())
                .ok_or_else(|| ApiError::Parse("Field inlineData.data kosong.".into()))?;
            let mime = inline
                .get("mimeType")
                .or_else(|| inline.get("mime_type"))
                .and_then(|m| m.as_str())
                .unwrap_or(requested_format)
                .to_string();
            let raw_bytes = BASE64
                .decode(b64.trim())
                .map_err(|e| ApiError::Parse(format!("Base64 audio gagal didecode: {e}")))?;

            let (final_bytes, final_mime, ext) = if is_wav(&raw_bytes) {
                (raw_bytes, "audio/wav".to_string(), "wav".to_string())
            } else if mime.to_ascii_lowercase().contains("l16")
                || mime.to_ascii_lowercase().contains("pcm")
            {
                let sample_rate = parse_sample_rate_from_mime(&mime).unwrap_or(24_000);
                let wrapped = wrap_pcm_l16_to_wav(&raw_bytes, sample_rate, 1);
                (wrapped, "audio/wav".to_string(), "wav".to_string())
            } else {
                (raw_bytes, mime, "wav".to_string())
            };

            let duration_secs = wav_duration_secs(&final_bytes).unwrap_or(0.0);
            return Ok(TtsAudio {
                bytes: final_bytes,
                mime_type: final_mime,
                extension: ext,
                duration_secs,
            });
        }
    }

    Err(ApiError::Parse(
        "Respons API tidak berisi data audio (inlineData).".into(),
    ))
}

fn parse_sample_rate_from_mime(mime: &str) -> Option<u32> {
    for part in mime.split(';') {
        let trimmed = part.trim();
        if let Some(val) = trimmed.strip_prefix("rate=") {
            if let Ok(rate) = val.trim().parse::<u32>() {
                return Some(rate);
            }
        }
    }
    None
}

pub fn parse_models_response(raw_json: &str) -> Result<Vec<ModelInfo>, ApiError> {
    let v: Value = serde_json::from_str(raw_json)
        .map_err(|e| ApiError::Parse(format!("JSON models tidak valid: {e}")))?;

    if let Some(err_obj) = v.get("error") {
        let status = err_obj
            .get("code")
            .and_then(|c| c.as_u64())
            .unwrap_or(500) as u16;
        let message = err_obj
            .get("message")
            .and_then(|m| m.as_str())
            .unwrap_or("Unknown API error")
            .to_string();
        return Err(ApiError::Remote { status, message });
    }

    let arr = v
        .get("models")
        .and_then(|m| m.as_array())
        .ok_or_else(|| ApiError::Parse("Field models tidak ditemukan.".into()))?;

    let mut found = Vec::new();
    for item in arr {
        let name = item.get("name").and_then(|n| n.as_str()).unwrap_or("");
        let id = name.strip_prefix("models/").unwrap_or(name).to_string();
        let lower = id.to_ascii_lowercase();
        if lower.contains("tts") || lower.contains("speech") {
            let display = item
                .get("displayName")
                .and_then(|d| d.as_str())
                .unwrap_or(&id)
                .to_string();
            let desc = item
                .get("description")
                .and_then(|d| d.as_str())
                .unwrap_or("Gemini TTS model")
                .to_string();
            found.push(ModelInfo {
                id,
                display_name: display,
                description: desc,
                source: "api".to_string(),
            });
        }
    }

    if found.is_empty() {
        Ok(default_models())
    } else {
        Ok(found)
    }
}

pub fn parse_voices_page(raw_json: &str) -> Result<(Vec<VoicePreset>, Option<String>), ApiError> {
    let v: Value = serde_json::from_str(raw_json)
        .map_err(|e| ApiError::Parse(format!("JSON voices tidak valid: {e}")))?;

    if let Some(err_obj) = v.get("error") {
        let status = err_obj
            .get("code")
            .and_then(|c| c.as_u64())
            .unwrap_or(500) as u16;
        let message = err_obj
            .get("message")
            .and_then(|m| m.as_str())
            .unwrap_or("Unknown API error")
            .to_string();
        return Err(ApiError::Remote { status, message });
    }

    let arr = v
        .get("voices")
        .and_then(|m| m.as_array())
        .ok_or_else(|| ApiError::Parse("Field voices tidak ditemukan.".into()))?;

    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let id = item
            .get("id")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .trim();
        if id.is_empty() {
            continue;
        }
        let display = item
            .get("display_name")
            .or_else(|| item.get("displayName"))
            .and_then(|x| x.as_str())
            .unwrap_or(id)
            .trim();
        let lang = item
            .get("language_code")
            .or_else(|| item.get("languageCode"))
            .and_then(|x| x.as_str())
            .map(str::to_string);
        let accent = item
            .get("accent")
            .and_then(|x| x.as_str())
            .map(str::to_string);
        let gender = item
            .get("gender")
            .and_then(|x| x.as_str())
            .map(str::to_string);
        let persona = item
            .get("persona")
            .and_then(|x| x.as_str())
            .unwrap_or("Prebuilt");
        let desc = item
            .get("description")
            .and_then(|x| x.as_str())
            .unwrap_or("");
        let group = lang.clone().unwrap_or_else(|| persona.to_string());
        let short_desc = if !desc.is_empty() {
            format!("{} — {}", display, desc)
        } else {
            display.to_string()
        };
        out.push(VoicePreset {
            name: id.to_string(),
            group,
            description: short_desc,
            language_code: lang,
            gender,
            accent,
        });
    }

    let next_token = v
        .get("next_page_token")
        .or_else(|| v.get("nextPageToken"))
        .and_then(|t| t.as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    Ok((out, next_token))
}

pub fn fetch_voices(base_url: &str, api_key: &str) -> Result<Vec<VoicePreset>, ApiError> {
    if api_key.trim().is_empty() {
        return Err(ApiError::MissingApiKey);
    }
    let mut all = Vec::new();
    let mut page_token: Option<String> = None;

    for _ in 0..4 {
        let mut url = format!(
            "{}/voices?key={}&pageSize=1000",
            base_url.trim_end_matches('/'),
            api_key.trim()
        );
        if let Some(tok) = page_token.as_deref() {
            url.push_str("&pageToken=");
            url.push_str(tok);
        }
        let output = Command::new("/usr/bin/curl")
            .args(["-sS", "--max-time", "45", "-w", "\n%{http_code}", &url])
            .output()
            .map_err(|e| ApiError::Network(e.to_string()))?;

        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr);
            return Err(ApiError::Network(err.trim().to_string()));
        }

        let (body, status) = split_curl_body_and_status(&output.stdout)?;
        if status >= 400 {
            return Err(extract_remote_error(status, &body));
        }
        let (page, next) = parse_voices_page(&body)?;
        all.extend(page);
        if next.is_none() {
            break;
        }
        page_token = next;
    }

    if all.is_empty() {
        Ok(tts_core::default_voices())
    } else {
        Ok(all)
    }
}

pub fn fetch_models(base_url: &str, api_key: &str) -> Result<Vec<ModelInfo>, ApiError> {
    if api_key.trim().is_empty() {
        return Err(ApiError::MissingApiKey);
    }
    let url = format!("{}/models?key={}", base_url.trim_end_matches('/'), api_key.trim());
    let output = Command::new("/usr/bin/curl")
        .args(["-sS", "--max-time", "30", "-w", "\n%{http_code}", &url])
        .output()
        .map_err(|e| ApiError::Network(e.to_string()))?;

    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        return Err(ApiError::Network(err.trim().to_string()));
    }

    let (body, status) = split_curl_body_and_status(&output.stdout)?;
    if status >= 400 {
        return Err(extract_remote_error(status, &body));
    }
    parse_models_response(&body)
}

pub fn synthesize_speech(
    base_url: &str,
    api_key: &str,
    req: &TtsRequest,
) -> Result<TtsAudio, ApiError> {
    if api_key.trim().is_empty() {
        return Err(ApiError::MissingApiKey);
    }
    tts_core::validate_request(req).map_err(ApiError::Validation)?;

    let payload = build_generate_payload(req);
    let body_bytes =
        serde_json::to_vec(&payload).map_err(|e| ApiError::Parse(e.to_string()))?;
    let url = format!(
        "{}/models/{}:generateContent?key={}",
        base_url.trim_end_matches('/'),
        req.model.trim(),
        api_key.trim()
    );

    let mut child = Command::new("/usr/bin/curl")
        .args([
            "-sS",
            "--max-time",
            "120",
            "-X",
            "POST",
            "-H",
            "Content-Type: application/json",
            "--data-binary",
            "@-",
            "-w",
            "\n%{http_code}",
            &url,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| ApiError::Network(e.to_string()))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(&body_bytes)
            .map_err(|e| ApiError::Network(e.to_string()))?;
    }

    let output = child
        .wait_with_output()
        .map_err(|e| ApiError::Network(e.to_string()))?;

    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        return Err(ApiError::Network(err.trim().to_string()));
    }

    let (body, status) = split_curl_body_and_status(&output.stdout)?;
    if status >= 400 {
        return Err(extract_remote_error(status, &body));
    }
    parse_generate_response(&body, &req.output_format)
}

fn split_curl_body_and_status(raw: &[u8]) -> Result<(String, u16), ApiError> {
    let text = String::from_utf8_lossy(raw);
    let trimmed = text.trim_end();
    let idx = trimmed
        .rfind('\n')
        .ok_or_else(|| ApiError::Parse("Status HTTP tidak ditemukan pada respons curl.".into()))?;
    let body = trimmed[..idx].to_string();
    let code = trimmed[idx + 1..]
        .trim()
        .parse::<u16>()
        .map_err(|_| ApiError::Parse("Kode HTTP tidak valid.".into()))?;
    Ok((body, code))
}

fn extract_remote_error(status: u16, body: &str) -> ApiError {
    if let Ok(v) = serde_json::from_str::<Value>(body) {
        if let Some(msg) = v
            .get("error")
            .and_then(|e| e.get("message"))
            .and_then(|m| m.as_str())
        {
            return ApiError::Remote {
                status,
                message: msg.to_string(),
            };
        }
    }
    ApiError::Remote {
        status,
        message: body.chars().take(240).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tts_core::{SpeakerTurn, wrap_pcm_l16_to_wav};

    #[test]
    fn builds_single_speaker_payload_with_separate_style() {
        let req = TtsRequest {
            model: "gemini-3.8-flash-tts".into(),
            mode: SpeakerMode::Single,
            title: None,
            style_instructions: Some("Hangat dan tenang".into()),
            text: "Halo Nusantara <short pause>".into(),
            voice: "Kore".into(),
            voice_design: Some("wanita 30 tahun".into()),
            language_code: Some("id-ID".into()),
            turns: vec![],
            temperature: 0.8,
            output_format: "audio/wav".into(),
            seed: Some(42),
        };

        let p = build_generate_payload(&req);
        assert_eq!(p["contents"][0]["parts"][0]["text"], "Halo Nusantara <short pause>");
        assert_eq!(
            p["contents"][0]["parts"][0]["speech_metadata"]["style"],
            "Hangat dan tenang"
        );
        assert!(p.get("systemInstruction").is_none());
        assert_eq!(p["generationConfig"]["responseModalities"][0], "AUDIO");
        assert_eq!(p["generationConfig"]["speechConfig"]["languageCode"], "id-ID");
        assert_eq!(
            p["generationConfig"]["speechConfig"]["voiceConfig"]["prebuiltVoiceConfig"]["voiceName"],
            "Kore"
        );
        assert_eq!(p["generationConfig"]["seed"], 42);
    }

    #[test]
    fn builds_multi_speaker_payload() {
        let req = TtsRequest {
            model: "gemini-3.8-flash-tts".into(),
            mode: SpeakerMode::Multi,
            title: None,
            style_instructions: None,
            text: String::new(),
            voice: String::new(),
            voice_design: None,
            language_code: Some("auto".into()),
            turns: vec![
                SpeakerTurn {
                    speaker: "Host".into(),
                    voice: "Kore".into(),
                    text: "Selamat malam".into(),
                },
                SpeakerTurn {
                    speaker: "Guest".into(),
                    voice: "Charon".into(),
                    text: "Halo!".into(),
                },
            ],
            temperature: 1.0,
            output_format: "audio/wav".into(),
            seed: None,
        };

        let p = build_generate_payload(&req);
        assert!(p["generationConfig"]["speechConfig"]["multiSpeakerVoiceConfig"]["speakerVoiceConfigs"]
            .as_array()
            .unwrap()
            .len() == 2);
        assert!(p["generationConfig"]["speechConfig"].get("languageCode").is_none());
    }

    #[test]
    fn parses_wav_and_wraps_raw_pcm() {
        let wav = wrap_pcm_l16_to_wav(&vec![0u8; 4800], 24_000, 1);
        let b64_wav = BASE64.encode(&wav);
        let json_wav = json!({
            "candidates": [{
                "content": {
                    "parts": [{
                        "inlineData": { "mimeType": "audio/wav", "data": b64_wav }
                    }]
                }
            }]
        })
        .to_string();
        let parsed = parse_generate_response(&json_wav, "audio/wav").unwrap();
        assert!(is_wav(&parsed.bytes));
        assert!(parsed.duration_secs > 0.05);

        let b64_pcm = BASE64.encode(vec![0u8; 4800]);
        let json_pcm = json!({
            "candidates": [{
                "content": {
                    "parts": [{
                        "inlineData": { "mimeType": "audio/l16;rate=24000", "data": b64_pcm }
                    }]
                }
            }]
        })
        .to_string();
        let parsed_pcm = parse_generate_response(&json_pcm, "audio/l16").unwrap();
        assert!(is_wav(&parsed_pcm.bytes));
        assert_eq!(parsed_pcm.mime_type, "audio/wav");
    }

    #[test]
    fn parses_models_filtered_for_tts() {
        let json_models = json!({
            "models": [
                { "name": "models/gemini-2.5-flash", "displayName": "Flash" },
                { "name": "models/gemini-3.8-flash-tts", "displayName": "Gemini 3.8 Flash TTS", "description": "TTS" }
            ]
        })
        .to_string();
        let models = parse_models_response(&json_models).unwrap();
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].id, "gemini-3.8-flash-tts");
        assert_eq!(models[0].source, "api");
    }
}
