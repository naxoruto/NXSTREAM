//! Pantallas. En macOS esta capa es CoreGraphics; en Windows se implementará
//! con `EnumDisplayMonitors`. De momento la lista está vacía: la interfaz
//! arranca sin fuentes de pantalla hasta que exista la captura.

/// Identificadores de las pantallas activas.
pub fn active_displays() -> Vec<u32> {
    Vec::new()
}

/// Identificador estable de una pantalla (en macOS es su UUID).
pub fn display_uuid(_id: u32) -> String {
    String::new()
}
