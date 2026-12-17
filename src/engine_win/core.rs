//! Motor de NXSTREAM para Windows: estado, hilo compositor, captura y grabación.
//!
//! Primer hito: captura de una ventana con Windows Graphics Capture, preview
//! en la interfaz, audio WASAPI (micrófono y proceso de la ventana) y MP4
//! H.264/AAC con `windows-capture::encoder` (Media Foundation).
//! La emisión RTMP a Twitch/TikTok todavía no está conectada.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use windows_capture::encoder::{
    AudioSettingsBuilder, ContainerSettingsBuilder, VideoEncoder, VideoSettingsBuilder,
    VideoSettingsSubType,
};

use crate::config::{
    AudioSettings, Canvas, ChatHighlight, ChatMessage, Config, Crop, Destination, Rect, Scene,
    SourceKind, TransitionSettings, TwitchAlert, VideoSettings,
};
use crate::engine::audio::{self, AudioBus, Mixer};
use crate::engine::capture::{self, CaptureShared, WindowCaptureControl};
use crate::engine::compose;
use crate::engine::enhanced::EnhancedState;
use crate::engine::gpu::{EncoderStatus, GpuStats};
use crate::engine::sys::{FrameData, PixelBuffer};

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

struct CaptureEntry {
    shared: Arc<CaptureShared>,
    control: Option<WindowCaptureControl>,
}

/// Grabación en curso: codificador MF + hilos de captura de audio.
struct Recorder {
    encoder: VideoEncoder,
    path: PathBuf,
    started: Instant,
    width: u32,
    height: u32,
    audio_bus: Arc<AudioBus>,
    audio_stop: Arc<AtomicBool>,
    audio_threads: Vec<JoinHandle<()>>,
    audio_enabled: bool,
    first_video: Option<Instant>,
    audio_sent_frames: u64,
    frames_sent: u64,
    flip_buf: Vec<u8>,
}

#[derive(Clone)]
pub struct Engine {
    inner: Arc<Inner>,
}

struct Inner {
    mixer: Arc<Mixer>,
    messages: Mutex<Arc<Vec<ChatMessage>>>,
    streaming: AtomicBool,
    recording: AtomicBool,
    shutdown: AtomicBool,
    scene: Mutex<Scene>,
    video: Mutex<VideoSettings>,
    vertical: Mutex<Option<(u32, u32)>>,
    audio: Mutex<AudioSettings>,
    preview_canvases: Mutex<[bool; 2]>,
    previews: Mutex<[Option<PixelBuffer>; 2]>,
    preview_tx: async_channel::Sender<()>,
    preview_seen: Mutex<Option<Instant>>,
    captures: Mutex<HashMap<u32, CaptureEntry>>,
    capture_failures: Mutex<HashMap<u32, Instant>>,
    recorder: Mutex<Option<Recorder>>,
    record_started: Mutex<Option<Instant>>,
    record_path: Mutex<Option<PathBuf>>,
    last_record_error: Mutex<Option<String>>,
    levels: Mutex<Levels>,
    last_mic_at: Mutex<Option<Instant>>,
    last_sys_at: Mutex<Option<Instant>>,
    frames: AtomicU64,
    render_fps: AtomicU32,
}

fn canvas_index(canvas: Canvas) -> usize {
    match canvas {
        Canvas::Main => 0,
        Canvas::Vertical => 1,
    }
}

impl Engine {
    pub fn new(config: &Config) -> (Self, async_channel::Receiver<()>) {
        let (tx, rx) = async_channel::unbounded();
        let scene = config.active_scene().clone();
        let inner = Arc::new(Inner {
            mixer: Arc::new(Mixer::new()),
            messages: Mutex::new(Arc::new(Vec::new())),
            streaming: AtomicBool::new(false),
            recording: AtomicBool::new(false),
            shutdown: AtomicBool::new(false),
            scene: Mutex::new(scene),
            video: Mutex::new(config.video.clone()),
            vertical: Mutex::new(None),
            audio: Mutex::new(config.audio.clone()),
            preview_canvases: Mutex::new([true, false]),
            previews: Mutex::new([None, None]),
            preview_tx: tx,
            preview_seen: Mutex::new(None),
            captures: Mutex::new(HashMap::new()),
            capture_failures: Mutex::new(HashMap::new()),
            recorder: Mutex::new(None),
            record_started: Mutex::new(None),
            record_path: Mutex::new(None),
            last_record_error: Mutex::new(None),
            levels: Mutex::new(Levels::default()),
            last_mic_at: Mutex::new(None),
            last_sys_at: Mutex::new(None),
            frames: AtomicU64::new(0),
            render_fps: AtomicU32::new(0),
        });
        let thread_inner = Arc::clone(&inner);
        let spawned = thread::Builder::new()
            .name("nx-compositor".into())
            .spawn(move || compositor_loop(thread_inner));
        if let Err(error) = spawned {
            eprintln!("[nx] no se pudo crear el hilo compositor: {error}");
        }
        (Engine { inner }, rx)
    }

    pub fn mixer(&self) -> &Arc<Mixer> {
        &self.inner.mixer
    }

    pub fn set_chat_messages(&self, messages: Vec<ChatMessage>) {
        *self.inner.messages.lock().unwrap() = Arc::new(messages);
    }

    pub fn wants_chat_feed(&self) -> bool {
        false
    }

    pub fn chat_messages(&self) -> Arc<Vec<ChatMessage>> {
        self.inner.messages.lock().unwrap().clone()
    }

    pub fn set_chat_highlight(&self, _chat: Option<ChatHighlight>) {}
    pub fn set_twitch_alert(&self, _alert: Option<TwitchAlert>) {}

    pub fn set_scene(&self, scene: &Scene) {
        *self.inner.scene.lock().unwrap() = scene.clone();
    }

    pub fn set_scenes(&self, _scenes: &[Scene]) {}

    pub fn set_source_geometry(&self, id: u64, canvas: Canvas, rect: Rect, crop: Crop) {
        let mut scene = self.inner.scene.lock().unwrap();
        if let Some(source) = scene.sources.iter_mut().find(|s| s.id == id) {
            source.set_geometry(canvas, rect, crop);
        }
    }

    pub fn set_hide_notifications(&self, _on: bool) {}
    pub fn set_transition(&self, _transition: TransitionSettings) {}

    pub fn in_transition(&self) -> bool {
        false
    }

    pub fn set_video(&self, video: &VideoSettings) {
        *self.inner.video.lock().unwrap() = video.clone();
    }

    pub fn set_vertical(&self, size: Option<(u32, u32)>) {
        *self.inner.vertical.lock().unwrap() = size;
    }

    pub fn set_preview_canvases(&self, canvases: &[Canvas]) {
        let mut shown = [false, false];
        for canvas in canvases {
            shown[canvas_index(*canvas)] = true;
        }
        *self.inner.preview_canvases.lock().unwrap() = shown;
    }

    pub fn restart_capture(&self, _kind: &SourceKind) {}
    pub fn apply_audio(&self, audio: &AudioSettings) {
        *self.inner.audio.lock().unwrap() = audio.clone();
    }

    pub fn check_audio_devices(&self) {}

    pub fn frame_health(&self, _scene: &Scene) -> Vec<(u64, FrameHealth)> {
        Vec::new()
    }

    pub fn preview_frame(&self, canvas: Canvas) -> Option<PixelBuffer> {
        self.inner.previews.lock().unwrap()[canvas_index(canvas)].clone()
    }

    pub fn set_preview_size(&self, _canvas: Canvas, _width: u32, _height: u32) {}

    pub fn preview_seen(&self) {
        *self.inner.preview_seen.lock().unwrap() = Some(Instant::now());
    }

    pub fn preview_visible(&self) -> bool {
        self.inner.preview_seen.lock().unwrap().is_some_and(|t| t.elapsed() < Duration::from_secs(1))
    }

    pub fn chat_rect(&self, _canvas: Canvas) -> Option<(f32, f32, f32, f32)> {
        None
    }

    pub fn native_size(&self, source_id: u64) -> Option<(f32, f32)> {
        let scene = self.inner.scene.lock().unwrap();
        let source = scene.sources.iter().find(|s| s.id == source_id)?;
        let SourceKind::Window { window_id, .. } = &source.kind else { return None };
        let captures = self.inner.captures.lock().unwrap();
        let latest = captures.get(window_id)?.shared.latest.lock().unwrap().clone()?;
        Some((latest.width as f32, latest.height as f32))
    }

    pub fn is_streaming(&self) -> bool {
        self.inner.streaming.load(Ordering::Relaxed)
    }

    pub fn is_recording(&self) -> bool {
        self.inner.recording.load(Ordering::Relaxed)
    }

    pub fn start_stream(&self, _config: &Config) -> anyhow::Result<()> {
        anyhow::bail!("La emisión a Twitch/TikTok desde NXSTREAM para Windows todavía no está conectada.")
    }

    pub fn add_destination(&self, _dest: &Destination, _config: &Config) -> anyhow::Result<()> {
        anyhow::bail!("La emisión a Twitch/TikTok desde NXSTREAM para Windows todavía no está conectada.")
    }

    pub fn remove_destination(&self, _id: u64) {}

    pub fn resync_stream(&self) -> bool {
        false
    }

    pub fn stop_stream(&self) {}

    pub fn start_record(&self, config: &Config) -> anyhow::Result<PathBuf> {
        // Media Foundation fuera de la ventana GPUI (p. ej. autoprueba) necesita
        // COM inicializado en el hilo que crea el codificador.
        let _ = wasapi::initialize_mta();
        if self.inner.shutdown.load(Ordering::Relaxed) {
            anyhow::bail!("NXSTREAM se está cerrando");
        }
        if self.is_recording() {
            if let Some(path) = self.inner.record_path.lock().unwrap().clone() {
                return Ok(path);
            }
        }
        if self.inner.recorder.lock().unwrap().is_some() {
            anyhow::bail!("Ya hay una grabación en curso");
        }
        let video = self.inner.video.lock().unwrap().clone();
        let (width, height, fps) = (video.width.max(2) & !1, video.height.max(2) & !1, video.fps.max(1));
        let out_dir = PathBuf::from(&config.output.record_dir);
        if let Err(error) = std::fs::create_dir_all(&out_dir) {
            anyhow::bail!("No se pudo crear la carpeta de grabaciones {}: {error}", out_dir.display());
        }
        let stamp = chrono::Local::now().format("%Y-%m-%d %H.%M.%S");
        let mut path = out_dir.join(format!("NXSTREAM {stamp}.mp4"));
        let mut n = 2;
        while path.exists() {
            path = out_dir.join(format!("NXSTREAM {stamp} ({n}).mp4"));
            n += 1;
        }

        // La interfaz pasa su configuración actual: puede haber cambiado
        // «Audio del sistema» justo antes de pulsar Grabar.
        let audio_settings = config.audio.clone();
        *self.inner.audio.lock().unwrap() = audio_settings.clone();
        let mic_on = audio_settings.mic_enabled && !audio_settings.mic_muted;
        let sys_on = audio_settings.system_enabled && !audio_settings.system_muted;
        let audio_enabled = mic_on || sys_on;

        let mut audio_builder = AudioSettingsBuilder::default();
        if !audio_enabled {
            audio_builder = audio_builder.disabled(true);
        } else {
            audio_builder = audio_builder.bitrate(config.output.audio_bitrate_kbps.max(64) * 1000);
        }
        let video_builder = VideoSettingsBuilder::new(width, height)
            .sub_type(VideoSettingsSubType::H264)
            .bitrate(config.output.video_bitrate_kbps.max(500) * 1000)
            .frame_rate(fps);
        let mut encoder = VideoEncoder::new(
            video_builder,
            audio_builder,
            ContainerSettingsBuilder::default(),
            &path,
        )
        .map_err(|e| anyhow::anyhow!("No se pudo abrir el codificador H.264/AAC: {e}"))?;

        // Arranca el audio lo antes posible, para que empiece junto al vídeo.
        let audio_bus = Arc::new(AudioBus::default());
        let audio_stop = Arc::new(AtomicBool::new(false));
        let mut audio_threads = Vec::new();
        if audio_enabled {
            if mic_on {
                match self.start_audio_thread(audio::Side::Mic, None, Arc::clone(&audio_bus), Arc::clone(&audio_stop)) {
                    Ok(handle) => audio_threads.push(handle),
                    Err(error) => eprintln!("[nx] audio del micrófono: {error}"),
                }
            }
            if sys_on {
                // El audio "del sistema" en Windows es el del proceso de la
                // ventana capturada (loopback por proceso, aislado con WASAPI).
                let pid = {
                    let scene = self.inner.scene.lock().unwrap();
                    scene.sources.iter().find_map(|source| match &source.kind {
                        SourceKind::Window { window_id, .. } => {
                            Some(platform::screen::window_process_id(*window_id as usize as isize))
                        }
                        _ => None,
                    })
                };
                if let Some(pid) = pid.filter(|p| *p != 0) {
                    match self.start_audio_thread(audio::Side::System, Some(pid), Arc::clone(&audio_bus), Arc::clone(&audio_stop)) {
                        Ok(handle) => audio_threads.push(handle),
                        Err(error) => eprintln!("[nx] audio del proceso {pid}: {error}"),
                    }
                } else {
                    eprintln!("[nx] audio del sistema pedido sin una ventana capturada: no hay proceso que aislar");
                }
            }
        }

        let rec = Recorder {
            encoder,
            path: path.clone(),
            started: Instant::now(),
            width,
            height,
            audio_bus,
            audio_stop,
            audio_threads,
            audio_enabled,
            first_video: None,
            audio_sent_frames: 0,
            frames_sent: 0,
            flip_buf: Vec::new(),
        };
        *self.inner.recorder.lock().unwrap() = Some(rec);
        *self.inner.record_started.lock().unwrap() = Some(Instant::now());
        *self.inner.record_path.lock().unwrap() = Some(path.clone());
        *self.inner.last_record_error.lock().unwrap() = None;
        self.inner.recording.store(true, Ordering::Relaxed);
        Ok(path)
    }

    fn start_audio_thread(
        &self,
        side: audio::Side,
        pid: Option<u32>,
        bus: Arc<AudioBus>,
        stop: Arc<AtomicBool>,
    ) -> Result<JoinHandle<()>, String> {
        audio::start_capture(side, pid, bus, stop)
    }

    pub fn stop_record(&self) -> Option<PathBuf> {
        if !self.inner.recording.load(Ordering::Relaxed) {
            return None;
        }
        self.inner.recording.store(false, Ordering::Relaxed);
        let rec = self.inner.recorder.lock().unwrap().take()?;
        rec.audio_stop.store(true, Ordering::Relaxed);
        for thread in rec.audio_threads {
            let _ = thread.join();
        }
        let Recorder { mut encoder, path, .. } = rec;
        match encoder.finish() {
            Ok(()) => {
                *self.inner.last_record_error.lock().unwrap() = None;
                *self.inner.record_started.lock().unwrap() = None;
                Some(path)
            }
            Err(error) => {
                *self.inner.last_record_error.lock().unwrap() = Some(format!("{error}"));
                *self.inner.record_started.lock().unwrap() = None;
                Some(path)
            }
        }
    }

    pub fn levels(&self) -> Levels {
        *self.inner.levels.lock().unwrap()
    }

    pub fn stats(&self) -> Stats {
        let recording = self.is_recording();
        let record_secs = if recording {
            self.inner.record_started.lock().unwrap().map(|t| t.elapsed().as_secs()).unwrap_or(0)
        } else {
            0
        };
        let record_bytes = self
            .inner
            .record_path
            .lock()
            .unwrap()
            .as_ref()
            .and_then(|p| std::fs::metadata(p).ok())
            .map(|m| m.len())
            .unwrap_or(0);
        Stats {
            recording,
            record_secs,
            record_bytes,
            record_error: self.inner.last_record_error.lock().unwrap().clone(),
            frames_encoded: self.inner.frames.load(Ordering::Relaxed),
            render_fps: self.inner.render_fps.load(Ordering::Relaxed) as f32,
            ..Stats::default()
        }
    }

    pub fn wait_for_outputs(&self) {}

    pub fn shutdown(&self) {
        self.inner.shutdown.store(true, Ordering::Relaxed);
        // Detener las capturas abiertas. No se espera al compositor.
        let entries: Vec<CaptureEntry> = self.inner.captures.lock().unwrap().drain().map(|(_, e)| e).collect();
        for mut entry in entries {
            if let Some(control) = entry.control.take() {
                let _ = control.stop();
            }
        }
    }
}

// ---------------------------------------------------------------------
// Hilo compositor
// ---------------------------------------------------------------------

fn compositor_loop(inner: Arc<Inner>) {
    let mut next_frame = Instant::now();
    let mut last_reconcile = Instant::now() - Duration::from_secs(1);
    let mut last_fps_t = Instant::now();
    let mut fps_frames: u32 = 0;
    let mut failures_logged: HashMap<u32, Instant> = HashMap::new();
    while !inner.shutdown.load(Ordering::Relaxed) {
        if last_reconcile.elapsed() >= Duration::from_millis(250) {
            reconcile_captures(&inner, &mut failures_logged);
            last_reconcile = Instant::now();
        }

        let fps = inner.video.lock().unwrap().fps.max(1).min(120);
        let period = Duration::from_nanos(1_000_000_000 / fps as u64);
        let now = Instant::now();
        if now < next_frame {
            let wait = (next_frame - now).min(Duration::from_millis(5));
            thread::sleep(wait);
            continue;
        }
        next_frame += period;
        if next_frame + period < now {
            next_frame = now + period;
        }

        let (width, height) = {
            let video = inner.video.lock().unwrap();
            (video.width.max(2) & !1, video.height.max(2) & !1)
        };
        let scene = inner.scene.lock().unwrap().clone();
        let frames = snapshot_capture_frames(&inner);
        let recording = inner.recording.load(Ordering::Relaxed);

        // Sin fuentes con imagen y sin grabar no hay nada que componer.
        if frames.is_empty() && !recording {
            continue;
        }

        let bgra = compose::compose_main(&scene, (width, height), &frames);
        let buffer = PixelBuffer(Arc::new(FrameData { width, height, bgra }));
        {
            let mut previews = inner.previews.lock().unwrap();
            previews[0] = Some(buffer.clone());
        }
        let _ = inner.preview_tx.try_send(());
        inner.frames.fetch_add(1, Ordering::Relaxed);
        fps_frames += 1;
        if last_fps_t.elapsed() >= Duration::from_secs(1) {
            inner.render_fps.store(fps_frames, Ordering::Relaxed);
            fps_frames = 0;
            last_fps_t = Instant::now();
        }

        if recording {
            let mut guard = inner.recorder.lock().unwrap();
            if let Some(rec) = guard.as_mut() {
                if let Err(error) = rec.send_video(&buffer.0.bgra) {
                    *inner.last_record_error.lock().unwrap() = Some(format!("{error}"));
                }
                if rec.audio_enabled {
                    rec.send_audio(&inner);
                }
            }
        }
    }
}

fn snapshot_capture_frames(inner: &Inner) -> HashMap<u32, Arc<FrameData>> {
    let captures = inner.captures.lock().unwrap();
    let mut frames = HashMap::new();
    for (id, entry) in captures.iter() {
        if let Some(frame) = entry.shared.latest.lock().unwrap().clone() {
            frames.insert(*id, frame);
        }
    }
    frames
}

fn reconcile_captures(inner: &Arc<Inner>, logged: &mut HashMap<u32, Instant>) {
    let wanted: Vec<u32> = {
        let scene = inner.scene.lock().unwrap();
        scene
            .sources
            .iter()
            .filter_map(|s| match &s.kind {
                SourceKind::Window { window_id, .. } => Some(*window_id),
                _ => None,
            })
            .collect()
    };

    // Parar las capturas que ya no pertenecen a la escena o cuya ventana se cerró.
    {
        let mut captures = inner.captures.lock().unwrap();
        let mut remove = Vec::new();
        for (id, entry) in captures.iter() {
            let closed = entry.shared.closed.load(Ordering::Relaxed);
            let still_wanted = wanted.contains(id);
            let alive = !closed && is_window_alive(*id);
            if !still_wanted || !alive {
                remove.push(*id);
            }
        }
        for id in remove {
            if let Some(mut entry) = captures.remove(&id) {
                if let Some(control) = entry.control.take() {
                    let _ = control.stop();
                }
            }
        }
    }

    // Arrancar las que faltan (con un respiro de 2 s entre intentos fallidos).
    for id in wanted {
        if inner.captures.lock().unwrap().contains_key(&id) {
            continue;
        }
        if let Some(at) = inner.capture_failures.lock().unwrap().get(&id) {
            if at.elapsed() < Duration::from_secs(2) {
                continue;
            }
        }
        match capture::start_window(id) {
            Ok((control, shared)) => {
                inner.capture_failures.lock().unwrap().remove(&id);
                inner.captures.lock().unwrap().insert(id, CaptureEntry { shared, control: Some(control) });
                logged.remove(&id);
            }
            Err(error) => {
                *inner.capture_failures.lock().unwrap().entry(id).or_insert_with(Instant::now) = Instant::now();
                if logged.get(&id).is_none_or(|t| t.elapsed() > Duration::from_secs(10)) {
                    eprintln!("[nx] no se pudo capturar la ventana {id}: {error}");
                    logged.insert(id, Instant::now());
                }
            }
        }
    }
}

fn is_window_alive(id: u32) -> bool {
    platform::screen::window_is_alive(id as usize as isize)
}

impl Recorder {
    fn send_video(&mut self, bgra_top_down: &[u8]) -> Result<(), String> {
        let now = Instant::now();
        let base = *self.first_video.get_or_insert(now);
        let timestamp = (now.duration_since(base).as_nanos() / 100) as i64;

        // `send_frame_buffer` de los proyectos de Media Foundation espera
        // BGRA de abajo a arriba; el compositor trabaja de arriba abajo.
        let row = self.width as usize * 4;
        let bytes = row * self.height as usize;
        if bgra_top_down.len() < bytes || row == 0 || self.height == 0 {
            return Err("fotograma incompleto".into());
        }
        if self.flip_buf.len() != bytes {
            self.flip_buf.resize(bytes, 0);
        }
        let height = self.height as usize;
        for y in 0..height {
            let src = (height - 1 - y) * row;
            let dst = y * row;
            self.flip_buf[dst..dst + row].copy_from_slice(&bgra_top_down[src..src + row]);
        }
        self.encoder
            .send_frame_buffer(&self.flip_buf, timestamp)
            .map_err(|e| format!("{e}"))?;
        self.frames_sent += 1;
        Ok(())
    }

    fn send_audio(&mut self, inner: &Inner) {
        let settings = inner.audio.lock().unwrap().clone();
        if !self.audio_enabled {
            return;
        }
        let mic_gain = if settings.mic_enabled && !settings.mic_muted { settings.mic_volume.max(0.0) } else { 0.0 };
        let sys_gain = if settings.system_enabled && !settings.system_muted { settings.system_volume.max(0.0) } else { 0.0 };

        // Reloj de audio: 48 000 marcos por segundo desde el primer vídeo. Cada
        // tick se envían EXACTAMENTE los marcos que faltan para ese tiempo; la
        // duración del audio sigue a la del vídeo, no a la de las colas.
        //
        // La entrega va 60 ms por detrás del reloj (cola de jitter): así las
        // colas de captura tienen margen cuando un paquete de WASAPI llega un
        // poco tarde. Los timestamps del codificador empiezan en 0 igualmente,
        // así que ese margen no retrasa el contenido respecto al vídeo.
        const JITTER_NS: u64 = 60_000_000;
        let now = Instant::now();
        let base = self.first_video.unwrap_or(now);
        let elapsed_ns = now.duration_since(base).as_nanos() as u64;
        if elapsed_ns < JITTER_NS {
            return;
        }
        let target = ((elapsed_ns - JITTER_NS) * 48_000 / 1_000_000_000) as u64;
        if target <= self.audio_sent_frames {
            return;
        }
        // Como mucho un segundo por tick; si el compositor se atrasa, el resto
        // se recupera en los ticks siguientes.
        let mut remaining = (target - self.audio_sent_frames).min(48_000) as usize;
        let mut last_mixed: Option<audio::MixedBlock> = None;
        let debug = std::env::var_os("NXSTREAM_AUDIO_DEBUG").is_some();
        let mut got_mic = 0usize;
        let mut got_sys = 0usize;
        let mut requested = 0usize;
        while remaining > 0 {
            let block = remaining.min(4_800); // bloques de 100 ms
            requested += block;
            let (pcm, mixed) = audio::mix_frames(&self.audio_bus, block, mic_gain, sys_gain);
            if let Err(error) = self.encoder.send_audio_buffer(&pcm, 0) {
                *inner.last_record_error.lock().unwrap() = Some(format!("{error}"));
                break;
            }
            self.audio_sent_frames += block as u64;
            remaining -= block;
            got_mic += mixed.mic_frames;
            got_sys += mixed.sys_frames;
            last_mixed = Some(mixed);
        }
        if debug {
            eprintln!(
                "[nx audio] t={:.3}s need={} got_mic={} got_sys={} backlog_mic={} backlog_sys={}",
                now.duration_since(base).as_secs_f64(),
                requested,
                got_mic,
                got_sys,
                self.audio_bus.backlog(audio::Side::Mic),
                self.audio_bus.backlog(audio::Side::System),
            );
        }
        if let Some(mixed) = last_mixed {
            if mixed.had_mic {
                *inner.last_mic_at.lock().unwrap() = Some(Instant::now());
            }
            if mixed.had_sys {
                *inner.last_sys_at.lock().unwrap() = Some(Instant::now());
            }
            let mut levels = inner.levels.lock().unwrap();
            levels.mic = (mixed.mic_peak, mixed.mic_peak);
            levels.system = (mixed.sys_peak, mixed.sys_peak);
            levels.master = (mixed.master_peak, mixed.master_peak);
            let mic_live = inner.last_mic_at.lock().unwrap().is_some_and(|t| t.elapsed() < Duration::from_millis(600));
            let sys_live = inner.last_sys_at.lock().unwrap().is_some_and(|t| t.elapsed() < Duration::from_millis(600));
            levels.mic_live = mic_live;
            levels.system_live = sys_live;
            levels.mic_clipping = mixed.mic_peak >= 0.999;
            inner.mixer.mic.set_live(mic_live);
            inner.mixer.system.set_live(sys_live);
        }
    }
}
