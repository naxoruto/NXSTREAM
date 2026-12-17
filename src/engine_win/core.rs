//! `Engine` de Windows: el contrato que usa la interfaz, sin implementación
//! todavía de captura, composición, salida ni grabación.

use crate::config::{
    AudioSettings, Canvas, ChatHighlight, ChatMessage, Config, Crop, Destination, Rect, Scene,
    SourceKind, TransitionSettings, TwitchAlert, VideoSettings,
};
use crate::engine::audio::Mixer;
use crate::engine::enhanced::EnhancedState;
use crate::engine::gpu::{EncoderStatus, GpuStats};
use crate::engine::sys::PixelBuffer;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DestState {
    Connecting,
    Live,
    Reconnecting { attempt: u32, error: String },
    Failed(String),
    Stopped,
}

#[derive(Clone, Debug, Default)]
pub struct DestStats {
    pub id: u64,
    pub state: Option<DestState>,
    pub kbps: u32,
    pub dropped_frames: u64,
    pub total_frames: u64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Levels {
    pub mic: (f32, f32),
    pub system: (f32, f32),
    pub master: (f32, f32),
    pub mic_live: bool,
    pub system_live: bool,
    pub mic_clipping: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CanvasBitrate {
    pub canvas: Canvas,
    pub current: u32,
    pub target: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Stats {
    pub render_fps: f32,
    pub streaming: bool,
    pub recording: bool,
    pub stream_secs: u64,
    pub record_secs: u64,
    pub frames_encoded: u64,
    pub frames_lagged: u64,
    pub frames_failed: u64,
    pub total_kbps: u32,
    pub dests: Vec<DestStats>,
    pub bitrates: Vec<CanvasBitrate>,
    pub record_bytes: u64,
    pub record_error: Option<String>,
    pub cpu_percent: f32,
    pub mem_mb: f32,
    pub gpu: GpuStats,
    pub encoders: Vec<EncoderStatus>,
    pub enhanced: Option<EnhancedState>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameHealth {
    Missing,
    Black,
    Ok,
}

#[derive(Clone)]
pub struct Engine {
    inner: Arc<Inner>,
}

struct Inner {
    mixer: Arc<Mixer>,
    streaming: AtomicBool,
    recording: AtomicBool,
    messages: parking_lot::Mutex<Arc<Vec<ChatMessage>>>,
    _preview_tx: async_channel::Sender<()>,
}

const NO_MOTOR: &str = "El motor de captura y grabación de Windows todavía no está conectado.";

impl Engine {
    pub fn new(_config: &Config) -> (Self, async_channel::Receiver<()>) {
        let (tx, rx) = async_channel::unbounded();
        let engine = Engine {
            inner: Arc::new(Inner {
                mixer: Arc::new(Mixer::new()),
                streaming: AtomicBool::new(false),
                recording: AtomicBool::new(false),
                messages: parking_lot::Mutex::new(Arc::new(Vec::new())),
                _preview_tx: tx,
            }),
        };
        (engine, rx)
    }

    pub fn mixer(&self) -> &Arc<Mixer> {
        &self.inner.mixer
    }

    pub fn set_chat_messages(&self, messages: Vec<ChatMessage>) {
        *self.inner.messages.lock() = Arc::new(messages);
    }

    pub fn wants_chat_feed(&self) -> bool {
        false
    }

    pub fn chat_messages(&self) -> Arc<Vec<ChatMessage>> {
        self.inner.messages.lock().clone()
    }

    pub fn set_chat_highlight(&self, _chat: Option<ChatHighlight>) {}
    pub fn set_twitch_alert(&self, _alert: Option<TwitchAlert>) {}
    pub fn set_scene(&self, _scene: &Scene) {}
    pub fn set_scenes(&self, _scenes: &[Scene]) {}
    pub fn set_source_geometry(&self, _id: u64, _canvas: Canvas, _rect: Rect, _crop: Crop) {}
    pub fn set_hide_notifications(&self, _on: bool) {}
    pub fn set_transition(&self, _transition: TransitionSettings) {}

    pub fn in_transition(&self) -> bool {
        false
    }

    pub fn set_video(&self, _video: &VideoSettings) {}
    pub fn set_vertical(&self, _size: Option<(u32, u32)>) {}
    pub fn set_preview_canvases(&self, _canvases: &[Canvas]) {}
    pub fn restart_capture(&self, _kind: &SourceKind) {}
    pub fn apply_audio(&self, _audio: &AudioSettings) {}
    pub fn check_audio_devices(&self) {}

    pub fn frame_health(&self, _scene: &Scene) -> Vec<(u64, FrameHealth)> {
        Vec::new()
    }

    pub fn preview_frame(&self, _canvas: Canvas) -> Option<PixelBuffer> {
        None
    }

    pub fn set_preview_size(&self, _canvas: Canvas, _width: u32, _height: u32) {}
    pub fn preview_seen(&self) {}

    pub fn preview_visible(&self) -> bool {
        false
    }

    pub fn chat_rect(&self, _canvas: Canvas) -> Option<(f32, f32, f32, f32)> {
        None
    }

    pub fn native_size(&self, _source_id: u64) -> Option<(f32, f32)> {
        None
    }

    pub fn is_streaming(&self) -> bool {
        self.inner.streaming.load(Ordering::Relaxed)
    }

    pub fn is_recording(&self) -> bool {
        self.inner.recording.load(Ordering::Relaxed)
    }

    pub fn start_stream(&self, _config: &Config) -> anyhow::Result<()> {
        anyhow::bail!("{NO_MOTOR}")
    }

    pub fn add_destination(&self, _dest: &Destination, _config: &Config) -> anyhow::Result<()> {
        anyhow::bail!("{NO_MOTOR}")
    }

    pub fn remove_destination(&self, _id: u64) {}

    pub fn resync_stream(&self) -> bool {
        false
    }

    pub fn stop_stream(&self) {}

    pub fn start_record(&self, _config: &Config) -> anyhow::Result<PathBuf> {
        anyhow::bail!("{NO_MOTOR}")
    }

    pub fn stop_record(&self) -> Option<PathBuf> {
        None
    }

    pub fn levels(&self) -> Levels {
        Levels::default()
    }

    pub fn stats(&self) -> Stats {
        Stats::default()
    }

    pub fn wait_for_outputs(&self) {}
    pub fn shutdown(&self) {}
}
