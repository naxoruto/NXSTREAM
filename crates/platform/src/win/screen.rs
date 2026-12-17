//! Enumeración de ventanas de Windows para el selector de fuentes.
//!
//! Todo el `unsafe` queda aquí; `engine_win::devices` consume estas funciones
//! y las convierte en los tipos de MiduLive.

use std::ffi::c_void;
use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT, TRUE};
use windows_sys::core::BOOL;
use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GWL_EXSTYLE, GetWindowLongW, GetWindowRect, GetWindowTextLengthW, GetWindowTextW,
    GetWindowThreadProcessId, IsWindow, IsWindowVisible, WS_EX_TOOLWINDOW,
};

/// Una ventana de nivel superior que se puede ofrecer como fuente.
#[derive(Clone, Debug)]
pub struct WindowEntry {
    /// `HWND` como entero. En Windows los handle caben en 32 bits.
    pub hwnd: isize,
    pub pid: u32,
    pub title: String,
    /// Nombre del ejecutable sin extensión (`JustVolley`, etc.).
    pub app: String,
    pub width: u32,
    pub height: u32,
}

struct EnumState {
    entries: Vec<WindowEntry>,
    own_pid: u32,
}

unsafe extern "system" fn visit(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let state = unsafe { &mut *(lparam as *mut EnumState) };
    if unsafe { IsWindowVisible(hwnd) } == 0 {
        return TRUE;
    }
    let len = unsafe { GetWindowTextLengthW(hwnd) };
    if len <= 0 {
        return TRUE;
    }
    let mut buf = vec![0u16; len as usize + 1];
    let n = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    if n <= 0 {
        return TRUE;
    }
    let title = String::from_utf16_lossy(&buf[..n as usize]);
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    if pid == 0 || pid == state.own_pid {
        return TRUE;
    }
    let ex = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } as u32;
    if ex & WS_EX_TOOLWINDOW != 0 {
        return TRUE;
    }
    // Ventanas "cloaked" (p. ej. UWP en segundo plano) no se pueden capturar.
    let mut cloaked = 0u32;
    let hr = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED as u32,
            &mut cloaked as *mut u32 as *mut c_void,
            std::mem::size_of::<u32>() as u32,
        )
    };
    if hr == 0 && cloaked != 0 {
        return TRUE;
    }
    let mut rect = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut rect) } == 0 {
        return TRUE;
    }
    let width = (rect.right - rect.left).max(0) as u32;
    let height = (rect.bottom - rect.top).max(0) as u32;
    if width < 120 || height < 80 {
        return TRUE;
    }
    let app = process_name(pid).unwrap_or_else(|| "Aplicación".to_string());
    state.entries.push(WindowEntry { hwnd: hwnd as isize, pid, title, app, width, height });
    TRUE
}

/// Ventanas visibles con título, de otras aplicaciones, con tamaño útil.
pub fn list_windows() -> Vec<WindowEntry> {
    let mut state = EnumState { entries: Vec::new(), own_pid: std::process::id() };
    unsafe { EnumWindows(Some(visit), &mut state as *mut EnumState as isize) };
    state.entries
}

/// PID del proceso dueño de una ventana.
pub fn window_process_id(hwnd: isize) -> u32 {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd as HWND, &mut pid) };
    pid
}

/// `IsWindow`: barato, para el bucle del compositor.
pub fn window_is_alive(hwnd: isize) -> bool {
    unsafe { IsWindow(hwnd as HWND) != 0 }
}

/// Crea el `GraphicsCaptureItem` de una ventana con el detalle del error de
/// Windows (la conversión de `windows-capture` lo tapa con un mensaje genérico).
pub fn capture_item_for_window(hwnd: isize) -> Result<windows::Graphics::Capture::GraphicsCaptureItem, String> {
    use windows::Graphics::Capture::GraphicsCaptureItem;
    use windows::Win32::Foundation::HWND as WinHwnd;
    use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
    let interop: IGraphicsCaptureItemInterop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()
        .map_err(|e| format!("factory IGraphicsCaptureItemInterop: {e:?}"))?;
    let item = unsafe { interop.CreateForWindow(WinHwnd(hwnd as *mut c_void)) }
        .map_err(|e| format!("CreateForWindow({hwnd:#x}): {e:?}"))?;
    Ok(item)
}

/// Inicializa WinRT en el hilo actual como hace la captura de FFmpeg:
/// `RoInitialize(MTA)` y contexto DPI por monitor. Sin esto, llamar a
/// `CreateForWindow` desde un hilo creado a mano puede devolver acceso denegado.
pub fn initialize_winrt_thread() {
    use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
    use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext};
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
    }
}

fn process_name(pid: u32) -> Option<String> {
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return None;
    }
    let mut buf = [0u16; 512];
    let mut size = buf.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut size) };
    unsafe { CloseHandle(handle) };
    if ok == 0 || size == 0 {
        return None;
    }
    let path = String::from_utf16_lossy(&buf[..size as usize]);
    let name = path.rsplit(['\\', '/']).next().unwrap_or(&path);
    Some(name.strip_suffix(".exe").or_else(|| name.strip_suffix(".EXE")).unwrap_or(name).to_string())
}
