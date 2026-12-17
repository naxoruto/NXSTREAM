//! Capa de plataforma de NXSTREAM para Windows.
//!
//! De momento expone las utilidades que ya usa la interfaz de MiduLive. Las
//! APIs de captura, audio y codificación de Windows se añaden aquí conforme
//! se conectan en `engine_win`.

pub mod cg;
pub mod input;
pub mod process;
pub mod screen;
