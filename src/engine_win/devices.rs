//! Dispositivos y superficies capturables en Windows.
//!
//! Por ahora son listas vacías: la enumeración real (ventanas con WGC,
//! monitores, cámaras y micrófonos con WASAPI) entra con la captura.

use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)]
pub struct DisplayInfo {
    pub id: u32,
    pub uuid: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WindowInfo {
    pub id: u32,
    pub title: String,
    pub app: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShareableContent {
    pub displays: Vec<DisplayInfo>,
    pub windows: Vec<WindowInfo>,
}

pub fn screen_permission() -> bool {
    true
}

pub fn request_screen_permission() -> bool {
    true
}

pub fn list_shareable() -> ShareableContent {
    let mut out = ShareableContent::default();
    for entry in platform::screen::list_windows() {
        // Los `u32` de MiduLive llevan el valor del HWND. En Windows los handle
        // de ventana son valores de 32 bits aunque el tipo nativo sea de 64.
        out.windows.push(WindowInfo {
            id: entry.hwnd as u32,
            title: entry.title,
            app: entry.app,
            width: entry.width,
            height: entry.height,
        });
    }
    out.windows.sort_by(|a, b| a.app.to_lowercase().cmp(&b.app.to_lowercase()).then(a.title.cmp(&b.title)));
    out
}

pub fn display_names() -> HashMap<u32, String> {
    HashMap::new()
}

pub fn main_display_id() -> u32 {
    0
}

pub fn list_cameras() -> Vec<DeviceInfo> {
    Vec::new()
}

pub fn list_microphones() -> Vec<DeviceInfo> {
    Vec::new()
}

pub fn default_microphone() -> Option<DeviceInfo> {
    None
}

pub fn name_from_unique_id(_id: &str) -> Option<String> {
    None
}

pub fn set_hide_notifications(_on: bool) {}
