//! Audio de NXSTREAM para Windows.
//!
//! Captura con WASAPI: micrófono por defecto y loopback por proceso (el audio
//! de la ventana capturada). Ambas fuentes se piden en float32 estéreo a
//! 48 kHz con conversión automática; el compositor las mezcla al vuelo.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use wasapi::{
    AudioClient, DeviceEnumerator, Direction, SampleType, StreamMode, WaveFormat, initialize_mta,
};

pub struct AudioInput {
    live: AtomicBool,
}

impl Default for AudioInput {
    fn default() -> Self {
        Self { live: AtomicBool::new(false) }
    }
}

impl AudioInput {
    pub fn is_live(&self) -> bool {
        self.live.load(Ordering::Relaxed)
    }

    pub fn set_live(&self, live: bool) {
        self.live.store(live, Ordering::Relaxed);
    }
}

pub struct Mixer {
    pub mic: Arc<AudioInput>,
    pub system: Arc<AudioInput>,
}

impl Mixer {
    pub fn new() -> Self {
        Self { mic: Arc::new(AudioInput::default()), system: Arc::new(AudioInput::default()) }
    }
}

impl Default for Mixer {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Side {
    Mic,
    System,
}

/// Colas de muestras float32 estéreo entrelazadas que llenan los hilos de
/// captura y vacía el compositor al ritmo de la grabación.
#[derive(Default)]
pub struct AudioBus {
    mic: Mutex<VecDeque<f32>>,
    system: Mutex<VecDeque<f32>>,
}

impl AudioBus {
    fn queue(&self, side: Side) -> &Mutex<VecDeque<f32>> {
        match side {
            Side::Mic => &self.mic,
            Side::System => &self.system,
        }
    }

    pub fn push(&self, side: Side, samples: &[f32]) {
        let mut queue = self.queue(side).lock().unwrap();
        queue.extend(samples.iter().copied());
        // Tope de seguridad: 4 s a 48 kHz estéreo. Si nadie lo consume, se tira
        // lo más viejo antes que crecer sin límite.
        const MAX: usize = 48_000 * 2 * 4;
        if queue.len() > MAX {
            let drop = queue.len() - MAX;
            queue.drain(..drop);
        }
    }

    /// Saca como mucho `max_frames` marcos (pares de muestras estéreo).
    fn take(&self, side: Side, max_frames: usize) -> Vec<f32> {
        let mut queue = self.queue(side).lock().unwrap();
        let n = queue.len().min(max_frames * 2);
        queue.drain(..n).collect()
    }

    pub fn backlog(&self, side: Side) -> usize {
        self.queue(side).lock().unwrap().len() / 2
    }
}

pub struct MixedBlock {
    pub mic_peak: f32,
    pub sys_peak: f32,
    pub master_peak: f32,
    pub had_mic: bool,
    pub had_sys: bool,
    pub mic_frames: usize,
    pub sys_frames: usize,
}

/// Mezcla exactamente `frames` marcos a PCM s16le estéreo. Toma de cada fuente
/// lo que haya hasta ese número; si una se queda corta se completa con silencio.
///
/// Es importante que el número de marcos lo fije el reloj (48 000/s) y no el
/// máximo de las dos colas: con micrófono y audio del sistema a la vez, sus
/// bloques llegan con longitudes algo distintas y rellenar hasta el máximo en
/// cada tick hacía que el audio durase más que el vídeo (desfase creciente) y
/// metía ceros en la fuente más corta (microcortes).
pub fn mix_frames(bus: &AudioBus, frames: usize, mic_gain: f32, sys_gain: f32) -> (Vec<u8>, MixedBlock) {
    let mic = bus.take(Side::Mic, frames);
    let sys = bus.take(Side::System, frames);
    let had_mic = !mic.is_empty();
    let had_sys = !sys.is_empty();
    let mut out = Vec::with_capacity(frames * 4);
    let (mut mic_peak, mut sys_peak, mut master_peak) = (0.0f32, 0.0f32, 0.0f32);
    for i in 0..frames * 2 {
        let m = mic.get(i).copied().unwrap_or(0.0);
        let s = sys.get(i).copied().unwrap_or(0.0);
        mic_peak = mic_peak.max(m.abs());
        sys_peak = sys_peak.max(s.abs());
        let value = (m * mic_gain + s * sys_gain).clamp(-1.0, 1.0);
        master_peak = master_peak.max(value.abs());
        out.extend_from_slice(&((value * 32767.0).round() as i16).to_le_bytes());
    }
    (out, MixedBlock { mic_peak, sys_peak, master_peak, had_mic, had_sys, mic_frames: mic.len() / 2, sys_frames: sys.len() / 2 })
}

/// Arranca un hilo de captura WASAPI. `pid = Some(x)` captura sólo el árbol de
/// procesos de `x` (loopback por proceso); `None` captura el micrófono por defecto.
pub fn start_capture(
    side: Side,
    pid: Option<u32>,
    bus: Arc<AudioBus>,
    stop: Arc<AtomicBool>,
) -> Result<JoinHandle<()>, String> {
    let name = match side {
        Side::Mic => "nx-mic",
        Side::System => "nx-proceso-audio",
    };
    thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            let _ = initialize_mta();
            if let Err(error) = run_capture(side, pid, &bus, &stop) {
                eprintln!("[nx] audio {side:?}: {error}");
            }
        })
        .map_err(|e| e.to_string())
}

fn run_capture(side: Side, pid: Option<u32>, bus: &AudioBus, stop: &AtomicBool) -> Result<(), String> {
    let enumerator = DeviceEnumerator::new().map_err(|e| format!("{e}"))?;
    let format = WaveFormat::new(32, 32, SampleType::Float, 48_000, 2, None);
    let mut client = match pid {
        Some(pid) => {
            AudioClient::new_application_loopback_client(pid, true).map_err(|e| format!("{e}"))?
        }
        None => enumerator
            .get_default_device(Direction::Capture)
            .map_err(|e| format!("{e}"))?
            .get_iaudioclient()
            .map_err(|e| format!("{e}"))?,
    };
    let mode = StreamMode::EventsShared { autoconvert: true, buffer_duration_hns: 0 };
    client.initialize_client(&format, Direction::Capture, mode, None).map_err(|e| format!("{e}"))?;
    let event = client.set_get_eventhandle().map_err(|e| format!("{e}"))?;
    let capture = client.get_audiocaptureclient().map_err(|e| format!("{e}"))?;
    client.start_stream().map_err(|e| format!("{e}"))?;
    let mut queue: VecDeque<u8> = VecDeque::new();
    while !stop.load(Ordering::Relaxed) {
        if let Ok(Some(frames)) = capture.get_next_packet_size() {
            if frames > 0 {
                let _ = capture.read_from_device_to_deque(&mut queue);
            }
        }
        // 2 canales × float32 = 8 bytes por fotograma de audio.
        let aligned = queue.len() / 8 * 8;
        if aligned > 0 {
            let bytes: Vec<u8> = queue.drain(..aligned).collect();
            let mut samples = Vec::with_capacity(aligned / 4);
            for chunk in bytes.chunks_exact(4) {
                samples.push(f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
            }
            bus.push(side, &samples);
        }
        // wait_for_event devuelve Err si vence el plazo: se comprueba `stop`.
        let _ = event.wait_for_event(150);
    }
    let _ = client.stop_stream();
    Ok(())
}
