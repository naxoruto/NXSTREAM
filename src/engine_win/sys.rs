//! Tipos del sistema usados por la interfaz. En macOS `PixelBuffer` es un
//! `CVPixelBuffer`; en Windows será el búfer de salida del compositor.

#[derive(Clone)]
pub struct PixelBuffer(pub std::sync::Arc<Vec<u8>>);
