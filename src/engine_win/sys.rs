//! Búfer de imagen que produce el motor de Windows.
//!
//! En macOS `PixelBuffer` envuelve un `CVPixelBuffer`; aquí es un búfer BGRA
//! en memoria (arriba-izquierda), compartido con `Arc` entre el compositor, el
//! preview y el grabador.

use std::sync::Arc;

/// Imagen BGRA de 8 bits por canal, con alfa.
pub struct FrameData {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

#[derive(Clone)]
pub struct PixelBuffer(pub Arc<FrameData>);

impl PixelBuffer {
    /// Identidad del búfer para que la interfaz sepa si ha llegado uno nuevo.
    pub fn serial(&self) -> usize {
        Arc::as_ptr(&self.0) as usize
    }

    /// Convierte el búfer en la imagen que pinta GPUI.
    ///
    /// `RenderImage` de GPUI guarda los bytes en orden BGRA aunque su tipo de
    /// búfer sea `Rgba<u8>`: por eso se le pasan tal cual, sin intercambiar canales.
    pub fn to_render_image(&self) -> Option<Arc<gpui::RenderImage>> {
        let frame = &self.0;
        let buffer: image::ImageBuffer<image::Rgba<u8>, Vec<u8>> =
            image::ImageBuffer::from_raw(frame.width, frame.height, frame.bgra.clone())?;
        let image = image::Frame::new(buffer);
        Some(Arc::new(gpui::RenderImage::new(vec![image])))
    }
}
