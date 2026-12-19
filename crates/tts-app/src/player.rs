use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink};
use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::time::{Duration, Instant};

pub struct NativePlayer {
    _stream: Option<OutputStream>,
    handle: Option<OutputStreamHandle>,
    sink: Option<Sink>,
    pub file_path: Option<String>,
    pub title: String,
    pub subtitle: String,
    pub duration_secs: f32,
    pub speed: f32,
    pub playing: bool,
    started_at: Option<Instant>,
    paused_elapsed: Duration,
}

impl Default for NativePlayer {
    fn default() -> Self {
        let (stream, handle) = match OutputStream::try_default() {
            Ok((s, h)) => (Some(s), Some(h)),
            Err(_) => (None, None),
        };
        Self {
            _stream: stream,
            handle,
            sink: None,
            file_path: None,
            title: "Belum ada audio".to_string(),
            subtitle: "Generate atau pilih dari riwayat".to_string(),
            duration_secs: 0.0,
            speed: 1.0,
            playing: false,
            started_at: None,
            paused_elapsed: Duration::ZERO,
        }
    }
}

impl NativePlayer {
    pub fn load_and_play(
        &mut self,
        path: &str,
        title: String,
        subtitle: String,
        duration_secs: f32,
        auto_play: bool,
    ) -> Result<(), String> {
        self.stop();
        self.file_path = Some(path.to_string());
        self.title = title;
        self.subtitle = subtitle;
        self.duration_secs = duration_secs.max(0.0);
        self.paused_elapsed = Duration::ZERO;
        self.started_at = None;
        self.playing = false;

        if auto_play {
            self.start_from_beginning()?;
        }
        Ok(())
    }

    fn start_from_beginning(&mut self) -> Result<(), String> {
        let path = self
            .file_path
            .as_deref()
            .ok_or_else(|| "Belum ada file audio.".to_string())?;
        if !Path::new(path).exists() {
            return Err("File audio tidak ditemukan di disk.".to_string());
        }
        let handle = self
            .handle
            .as_ref()
            .ok_or_else(|| "Output audio macOS tidak tersedia.".to_string())?;

        let file = File::open(path).map_err(|e| format!("Gagal membuka WAV: {e}"))?;
        let source = Decoder::new(BufReader::new(file))
            .map_err(|e| format!("Gagal decode WAV: {e}"))?;
        let sink = Sink::try_new(handle).map_err(|e| format!("Gagal membuat sink audio: {e}"))?;
        sink.set_speed(self.speed);
        sink.append(source);
        sink.play();

        self.sink = Some(sink);
        self.playing = true;
        self.paused_elapsed = Duration::ZERO;
        self.started_at = Some(Instant::now());
        Ok(())
    }

    pub fn toggle_play(&mut self) -> Result<(), String> {
        if let Some(sink) = self.sink.as_ref() {
            if sink.empty() {
                return self.start_from_beginning();
            }
            if self.playing {
                self.paused_elapsed = Duration::from_secs_f32(self.elapsed_secs());
                self.started_at = None;
                sink.pause();
                self.playing = false;
            } else {
                self.started_at = Some(Instant::now());
                sink.play();
                self.playing = true;
            }
            Ok(())
        } else {
            self.start_from_beginning()
        }
    }

    pub fn stop(&mut self) {
        if let Some(sink) = self.sink.take() {
            sink.stop();
        }
        self.playing = false;
        self.started_at = None;
        self.paused_elapsed = Duration::ZERO;
    }

    pub fn set_speed(&mut self, speed: f32) {
        if (self.speed - speed).abs() < 0.001 {
            return;
        }
        if self.playing {
            self.paused_elapsed = Duration::from_secs_f32(self.elapsed_secs());
            self.started_at = Some(Instant::now());
        }
        self.speed = speed;
        if let Some(sink) = self.sink.as_ref() {
            sink.set_speed(speed);
        }
    }

    pub fn tick(&mut self) {
        if let Some(sink) = self.sink.as_ref() {
            if self.playing && sink.empty() {
                self.playing = false;
                self.started_at = None;
                self.paused_elapsed = Duration::ZERO;
            }
        }
    }

    pub fn elapsed_secs(&self) -> f32 {
        let live = self
            .started_at
            .map(|t| t.elapsed().as_secs_f32() * self.speed)
            .unwrap_or(0.0);
        let total = self.paused_elapsed.as_secs_f32() + live;
        if self.duration_secs > 0.0 {
            total.min(self.duration_secs)
        } else {
            total
        }
    }

    pub fn progress(&self) -> f32 {
        if self.duration_secs <= 0.0 {
            0.0
        } else {
            (self.elapsed_secs() / self.duration_secs).clamp(0.0, 1.0)
        }
    }
}
