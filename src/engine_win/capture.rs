//! Captura de ventanas con Windows Graphics Capture.
//!
//! Cada ventana capturada tiene su `CaptureShared` con el último cuadro BGRA.
//! El hilo de captura lo escribe y el compositor lee una copia barata (`Arc`).

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use windows_capture::capture::{CaptureControl, Context, GraphicsCaptureApiHandler};
use windows_capture::frame::Frame;
use windows_capture::graphics_capture_api::InternalCaptureControl;
use windows_capture::settings::{
    ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings,
    MinimumUpdateIntervalSettings, SecondaryWindowSettings, Settings,
};
use windows_capture::window::Window;

use crate::engine::sys::FrameData;

pub type CaptureError = Box<dyn std::error::Error + Send + Sync>;
pub type WindowCaptureControl = CaptureControl<CaptureHandler, CaptureError>;

#[derive(Default)]
pub struct CaptureShared {
    /// Último cuadro recibido, en BGRA.
    pub latest: Mutex<Option<Arc<FrameData>>>,
    pub frames: AtomicU64,
    /// Marca de tiempo del último cuadro (ms desde el arranque).
    pub last_frame_ms: AtomicU64,
    /// La ventana se cerró o la captura terminó.
    pub closed: AtomicBool,
    pub error: Mutex<Option<String>>,
}

static EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
fn now_ms() -> u64 {
    EPOCH.get_or_init(Instant::now).elapsed().as_millis() as u64
}

pub struct CaptureHandler {
    shared: Arc<CaptureShared>,
}

impl GraphicsCaptureApiHandler for CaptureHandler {
    type Flags = Arc<CaptureShared>;
    type Error = CaptureError;

    fn new(ctx: Context<Self::Flags>) -> Result<Self, Self::Error> {
        Ok(Self { shared: ctx.flags })
    }

    fn on_frame_arrived(
        &mut self,
        frame: &mut Frame,
        _capture_control: InternalCaptureControl,
    ) -> Result<(), Self::Error> {
        let (width, height) = (frame.width(), frame.height());
        if width == 0 || height == 0 {
            return Ok(());
        }
        let mut padded = Vec::new();
        {
            let buffer = frame.buffer()?;
            let bytes = buffer.as_nopadding_buffer(&mut padded);
            let want = width as usize * height as usize * 4;
            if bytes.len() < want {
                return Ok(());
            }
            let data = FrameData { width, height, bgra: bytes[..want].to_vec() };
            *self.shared.latest.lock().unwrap() = Some(Arc::new(data));
        }
        self.shared.frames.fetch_add(1, Ordering::Relaxed);
        self.shared.last_frame_ms.store(now_ms(), Ordering::Relaxed);
        Ok(())
    }

    fn on_closed(&mut self) -> Result<(), Self::Error> {
        self.shared.closed.store(true, Ordering::Relaxed);
        Ok(())
    }
}

/// Empieza a capturar una ventana por su HWND. No bloquea: la captura corre en
/// su propio hilo y las tramas llegan a `shared`.
pub fn start_window(
    hwnd: u32,
) -> Result<(WindowCaptureControl, Arc<CaptureShared>), String> {
    let shared = Arc::new(CaptureShared::default());
    let window = Window::from_raw_hwnd(hwnd as usize as *mut std::ffi::c_void);
    let settings = Settings::new(
        window,
        CursorCaptureSettings::WithoutCursor,
        DrawBorderSettings::WithoutBorder,
        SecondaryWindowSettings::Default,
        MinimumUpdateIntervalSettings::Default,
        DirtyRegionSettings::Default,
        ColorFormat::Bgra8,
        shared.clone(),
    );
    let control = CaptureHandler::start_free_threaded(settings).map_err(|e| format!("{e:?}"))?;
    Ok((control, shared))
}
