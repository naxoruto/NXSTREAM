//! Utilidades del compositor que consulta la interfaz.

use crate::config::Countdown;

/// Tamaño de la tarjeta de cuenta atrás. En Windows la composición todavía no
/// existe, así que no se puede medir el texto: la interfaz trata `None` como
/// «no hay tamaño que reservar».
pub fn countdown_size(_countdown: &Countdown) -> Option<(f32, f32)> {
    None
}
