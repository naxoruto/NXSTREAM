//! Motor de NXSTREAM para Windows.
//!
//! Es el esqueleto con el contrato que ya consume la interfaz de MiduLive.
//! La captura (Windows Graphics Capture), la composición D3D11, el audio
//! WASAPI y la grabación NVENC se van conectando aquí. Hasta entonces la
//! interfaz abre, pero emitir o grabar devuelve un error explícito.

pub mod audio;
pub mod capture;
pub mod compose;
pub mod compositor;
pub mod devices;
pub mod enhanced;
pub mod gpu;
pub mod selftest;
pub mod sys;

mod core;

// Módulos de MiduLive sin dependencias de Apple: se reutilizan tal cual.
#[path = "../engine/flv.rs"]
pub mod flv;
#[path = "../engine/rtmp.rs"]
pub mod rtmp;

pub use self::core::{CanvasBitrate, DestState, DestStats, Engine, FrameHealth, Levels, Stats};
pub use self::sys::PixelBuffer;
