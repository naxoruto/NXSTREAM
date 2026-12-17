//! Composición del lienzo principal en CPU.
//!
//! Primer hito: fondo negro opaco y fuentes de ventana colocadas en su
//! rectángulo de escena (recorte y escala con SIMD). Las demás fuentes (texto,
//! imagen, web, cámara…) se conectarán aquí más adelante.

use std::collections::HashMap;
use std::sync::Arc;

use fast_image_resize::images::Image;
use fast_image_resize::{PixelType, ResizeOptions, Resizer};

use crate::config::{Canvas, Layout, Scene, SourceKind};
use crate::engine::sys::FrameData;

/// Compone `scene` en un búfer BGRA opaco de `size`.
pub fn compose_main(
    scene: &Scene,
    size: (u32, u32),
    frames: &HashMap<u32, Arc<FrameData>>,
) -> Vec<u8> {
    let (cw, ch) = size;
    let mut out = vec![0u8; cw as usize * ch as usize * 4];
    // Alfa opaca en todo el lienzo (el fondo es negro).
    for pixel in out.chunks_exact_mut(4) {
        pixel[3] = 255;
    }
    if cw == 0 || ch == 0 {
        return out;
    }
    for source in &scene.sources {
        let layout = source.layout(Canvas::Main);
        if !layout.visible || layout.w < 1.0 || layout.h < 1.0 {
            continue;
        }
        match &source.kind {
            SourceKind::Window { window_id, .. } => {
                if let Some(frame) = frames.get(window_id) {
                    draw_frame(&mut out, cw, ch, &layout, frame);
                }
            }
            SourceKind::Color { rgb } => draw_color(&mut out, cw, ch, &layout, *rgb),
            _ => {}
        }
    }
    out
}

/// Rectángulo destino redondeado y recortado al lienzo.
fn destination(layout: &Layout, cw: u32, ch: u32) -> Option<(u32, u32, u32, u32)> {
    let x0 = layout.x.round().max(0.0);
    let y0 = layout.y.round().max(0.0);
    let x1 = (layout.x + layout.w).round().min(cw as f32);
    let y1 = (layout.y + layout.h).round().min(ch as f32);
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    Some((x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32))
}

fn draw_color(out: &mut [u8], cw: u32, ch: u32, layout: &Layout, rgb: u32) {
    let Some((dx, dy, dw, dh)) = destination(layout, cw, ch) else { return };
    let (r, g, b) = ((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8);
    // El rectángulo puede sobresalir del lienzo: se rellena su intersección.
    let x_end = (layout.x.round().max(0.0) as u32 + dw).min(cw);
    let y_end = (layout.y.round().max(0.0) as u32 + dh).min(ch);
    for y in dy..y_end {
        for x in dx..x_end {
            let at = (y as usize * cw as usize + x as usize) * 4;
            out[at] = b;
            out[at + 1] = g;
            out[at + 2] = r;
            out[at + 3] = 255;
        }
    }
}

fn draw_frame(out: &mut [u8], cw: u32, ch: u32, layout: &Layout, frame: &Arc<FrameData>) {
    if frame.width == 0 || frame.height == 0 || frame.bgra.len() < 4 {
        return;
    }
    if layout.x + layout.w <= 0.0 || layout.y + layout.h <= 0.0 {
        return;
    }
    let Some((dx, dy, dw, dh)) = destination(layout, cw, ch) else { return };

    // Recorte en píxeles de la imagen original.
    let (fw, fh) = (frame.width as f32, frame.height as f32);
    let left = layout.crop.left.clamp(0.0, fw - 1.0);
    let top = layout.crop.top.clamp(0.0, fh - 1.0);
    let right = layout.crop.right.clamp(0.0, fw - left - 1.0);
    let bottom = layout.crop.bottom.clamp(0.0, fh - top - 1.0);
    let sw = (fw - left - right).max(1.0);
    let sh = (fh - top - bottom).max(1.0);

    // Si el rectángulo sobresale del lienzo, sólo se pinta la parte visible.
    let off_x = dx as i64 - layout.x.round() as i64;
    let off_y = dy as i64 - layout.y.round() as i64;
    let visible_w = dw.saturating_sub(off_x.max(0) as u32).min(cw - dx);
    let visible_h = dh.saturating_sub(off_y.max(0) as u32).min(ch - dy);

    let Ok(src) = Image::from_vec_u8(frame.width, frame.height, frame.bgra.clone(), PixelType::U8x4) else {
        return;
    };
    let mut dst = Image::new(dw, dh, PixelType::U8x4);
    let options = ResizeOptions::new()
        .crop(left as f64, top as f64, sw as f64, sh as f64)
        .resize_alg(fast_image_resize::ResizeAlg::Convolution(fast_image_resize::FilterType::Bilinear));
    let mut options = options;
    options.mul_div_alpha = false;
    let mut resizer = Resizer::new();
    if resizer.resize(&src, &mut dst, &options).is_err() {
        return;
    }
    let pixels = dst.buffer();
    let row_bytes = dw as usize * 4;
    for y in 0..visible_h {
        let src_row = (y + off_y.max(0) as u32) as usize * row_bytes;
        let src_x = off_x.max(0) as usize * 4;
        let dst_off = ((dy + y) as usize * cw as usize + dx as usize) * 4;
        let count = visible_w as usize * 4;
        out[dst_off..dst_off + count].copy_from_slice(&pixels[src_row + src_x..src_row + src_x + count]);
        // Alfa opaca: WGC puede dejar el canal alfa a cero.
        for x in 0..visible_w as usize {
            out[dst_off + x * 4 + 3] = 255;
        }
    }
}
