pub mod history;
pub mod keychain;
pub mod models;
pub mod wav;

pub use history::{sanitize_filename_slug, LocalStore, StorageError};
pub use keychain::{mask_api_key, MacKeychainStore, SecretError, SecretStore};
pub use models::*;
pub use wav::{is_wav, wav_duration_secs, wrap_pcm_l16_to_wav};

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use uuid::Uuid;

    #[test]
    fn mask_key_hides_middle() {
        assert_eq!(mask_api_key("AIzaSyABCDEF123456"), "AIza••••••••3456");
        assert_eq!(mask_api_key("short"), "••••••••");
    }

    #[test]
    fn strip_tags_and_estimate_duration() {
        let text = "Halo dunia <short pause> ini tes <breath>";
        assert_eq!(strip_vocal_tags(text), "Halo dunia ini tes");
        assert!(estimate_duration_secs(text) >= 1.0);
        assert_eq!(estimate_duration_secs("<short pause>"), 0.0);
    }

    #[test]
    fn validate_single_and_multi_requests() {
        let mut req = TtsRequest {
            model: "gemini-3.8-flash-tts".into(),
            mode: SpeakerMode::Single,
            title: None,
            style_instructions: None,
            text: "Selamat malam".into(),
            voice: "Kore".into(),
            voice_design: None,
            language_code: Some("id-ID".into()),
            turns: vec![],
            temperature: 1.0,
            output_format: "audio/wav".into(),
            seed: None,
        };
        assert!(validate_request(&req).is_ok());

        req.text = "   ".into();
        assert!(validate_request(&req).is_err());

        req.temperature = 2.5;
        req.text = "Halo".into();
        assert!(validate_request(&req).is_err());

        req.temperature = 1.0;
        req.mode = SpeakerMode::Multi;
        assert!(validate_request(&req).is_err());

        req.turns.push(SpeakerTurn {
            speaker: "Speaker 1".into(),
            voice: "Kore".into(),
            text: "Hai!".into(),
        });
        assert!(validate_request(&req).is_ok());
    }

    #[test]
    fn wrap_pcm_produces_valid_wav_and_duration() {
        // 1 second of silence at 24kHz mono 16-bit = 48000 bytes
        let pcm = vec![0u8; 48_000];
        let wav = wrap_pcm_l16_to_wav(&pcm, 24_000, 1);
        assert!(is_wav(&wav));
        let dur = wav_duration_secs(&wav).expect("duration");
        assert!((dur - 1.0).abs() < 0.01);
    }

    #[test]
    fn local_store_persists_and_deletes_history() {
        let base = std::env::temp_dir().join(format!("gemini-tts-test-{}", Uuid::new_v4()));
        let store = LocalStore::new(base.join("data"), base.join("out")).unwrap();
        let wav = wrap_pcm_l16_to_wav(&vec![0u8; 4800], 24_000, 1);
        let id = Uuid::new_v4();
        let mut item = HistoryItem {
            id,
            title: "Test VO".into(),
            model: "gemini-3.8-flash-tts".into(),
            mode: SpeakerMode::Single,
            voice_label: "Kore".into(),
            language_code: "id-ID".into(),
            style_instructions: "Hangat".into(),
            text_preview: "Halo".into(),
            file_name: "test_vo.wav".into(),
            file_path: String::new(),
            mime_type: "audio/wav".into(),
            size_bytes: 0,
            duration_secs: 0.1,
            created_at: Utc::now(),
        };

        store.save_audio_and_record(&mut item, &wav).unwrap();
        let list = store.list_history().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, id);
        assert!(std::path::Path::new(&list[0].file_path).exists());

        assert!(store.delete_history(id).unwrap());
        assert!(store.list_history().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn slug_sanitizes_titles() {
        assert_eq!(
            sanitize_filename_slug("52 Mappadendang Bugis! (v2)"),
            "52_mappadendang_bugis_v2"
        );
        assert_eq!(sanitize_filename_slug("!!!"), "voice_over");
    }
}
