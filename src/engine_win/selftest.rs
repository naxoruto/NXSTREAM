//! Autoprueba del motor Windows sin interfaz.
//!
//! Uso: `midulive.exe --nx-selftest-record <segundos> <subcadena del título>`.
//! Crea una escena con esa ventana, comprueba el preview un instante, graba a
//! MP4 y termina. Escribe en `NXSTREAM_SELFTEST_DIR` (por defecto `.tools/selftest`).

use std::path::PathBuf;
use std::time::Duration;

use crate::config::{AudioSettings, Canvas, Config, Scene, Source, SourceKind, VideoSettings};
use crate::engine::Engine;

fn save_png(buffer: &crate::engine::sys::PixelBuffer, path: &PathBuf) -> bool {
    let frame = &buffer.0;
    let mut rgba = frame.bgra.clone();
    for pixel in rgba.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    let Some(image) = image::RgbaImage::from_raw(frame.width, frame.height, rgba) else { return false };
    image.save(path).is_ok()
}

pub fn run(args: &[String]) -> i32 {
    // La autoprueba no crea la ventana GPUI, que es quien normalmente inicializa
    // COM. Sin esto, Media Foundation/WinRT llamados desde este hilo pueden
    // fallar con acceso denegado.
    let _ = wasapi::initialize_mta();
    platform::screen::initialize_winrt_thread();
    let seconds: u64 = args.first().and_then(|s| s.parse().ok()).unwrap_or(5);
    let needles: Vec<String> = args.iter().skip(1).map(|s| s.to_lowercase()).collect();
    if needles.is_empty() {
        eprintln!("uso: --nx-selftest-record <segundos> <subcadena del título>");
        return 2;
    }
    let out_dir = PathBuf::from(
        std::env::var("NXSTREAM_SELFTEST_DIR").unwrap_or_else(|_| ".tools/selftest".to_string()),
    );
    let _ = std::fs::create_dir_all(&out_dir);

    let windows = platform::screen::list_windows();
    let Some(window) = windows
        .iter()
        .find(|w| needles.iter().any(|n| w.title.to_lowercase().contains(n)))
    else {
        eprintln!("[nx-selftest] no encontré ninguna ventana que contenga {needles:?}");
        for w in &windows {
            eprintln!("  · [{}] {} ({}x{})", w.app, w.title, w.width, w.height);
        }
        return 3;
    };
    println!(
        "[nx-selftest] ventana elegida: «{}» ({}, {}x{}, hwnd={})",
        window.title, window.app, window.width, window.height, window.hwnd
    );
    match platform::screen::capture_item_for_window(window.hwnd) {
        Ok(_) => println!("[nx-selftest] CreateForWindow: OK"),
        Err(error) => println!("[nx-selftest] CreateForWindow FALLA: {error}"),
    }

    let mut config = Config::default();
    config.video = VideoSettings { width: 1280, height: 720, fps: 30, eco_preview: false };
    config.output.record_dir = out_dir.to_string_lossy().to_string();
    config.output.video_bitrate_kbps = 6000;
    // Con NXSTREAM_SELFTEST_SYSTEM=1 se prueba el loopback por proceso (el
    // "audio del sistema" de Windows = audio de la ventana capturada) en vez
    // del micrófono.
    let use_system = std::env::var_os("NXSTREAM_SELFTEST_SYSTEM").is_some();
    let both = std::env::var_os("NXSTREAM_SELFTEST_BOTH").is_some();
    config.audio = AudioSettings {
        mic_enabled: both || !use_system,
        system_enabled: both || use_system,
        mic_volume: 1.0,
        system_volume: 1.0,
        ..AudioSettings::default()
    };
    config.scenes = vec![Scene::new("Prueba")];
    let mut source = Source::new(
        window.title.clone(),
        SourceKind::Window { window_id: window.hwnd as u32, title: window.title.clone() },
        (1280, 720),
    );
    (source.x, source.y, source.w, source.h) = (0.0, 0.0, 1280.0, 720.0);
    config.scenes[0].sources.push(source);
    config.active_scene = config.scenes[0].id;

    let (engine, _preview) = Engine::new(&config);
    engine.set_scene(&config.scenes[0]);

    // Esperar a que la captura dé sus primeros cuadros y comprobar el preview.
    std::thread::sleep(Duration::from_secs(3));
    let mut preview_ok = false;
    if let Some(buffer) = engine.preview_frame(Canvas::Main) {
        let path = out_dir.join("preview.png");
        preview_ok = save_png(&buffer, &path);
        println!(
            "[nx-selftest] preview: {}x{} → {} ({preview_ok})",
            buffer.0.width,
            buffer.0.height,
            path.display()
        );
    } else {
        println!("[nx-selftest] SIN preview tras 3 s");
    }
    println!("[nx-selftest] stats antes de grabar: {:?}", engine.stats().frames_encoded);

    let path = match engine.start_record(&config) {
        Ok(path) => path,
        Err(error) => {
            eprintln!("[nx-selftest] start_record falló: {error:#}");
            engine.shutdown();
            return 4;
        }
    };
    println!("[nx-selftest] grabando {seconds} s → {}", path.display());
    std::thread::sleep(Duration::from_secs(seconds));
    let stats = engine.stats();
    println!(
        "[nx-selftest] durante: recording={} record_secs={} fps={} frames={} levels={:?} err={:?}",
        stats.recording,
        stats.record_secs,
        stats.render_fps,
        stats.frames_encoded,
        engine.levels(),
        stats.record_error
    );
    let stopped = engine.stop_record();
    println!("[nx-selftest] stop_record → {stopped:?}");
    let stats = engine.stats();
    println!(
        "[nx-selftest] final: bytes={} err={:?} preview_ok={preview_ok}",
        stats.record_bytes, stats.record_error
    );
    engine.shutdown();
    if stopped.is_some() { 0 } else { 5 }
}

/// Escribe una configuración de perfil (para MIDULIVE_CONFIG_DIR) con una
/// escena que contiene la ventana indicada. Sirve para probar el preview de
/// la interfaz sin editar a mano el JSON.
pub fn write_ui_config(out_dir: &str, needles: &[String]) -> i32 {
    let lowered: Vec<String> = needles.iter().map(|s| s.to_lowercase()).collect();
    let Some(window) = platform::screen::list_windows().into_iter().find(|w| {
        lowered.iter().any(|n| w.title.to_lowercase().contains(n))
    }) else {
        eprintln!("[nx-selftest] no encontré la ventana para el perfil");
        return 3;
    };
    let mut config = Config::default();
    config.video = VideoSettings { width: 1280, height: 720, fps: 30, eco_preview: false };
    config.scenes = vec![Scene::new("Prueba")];
    let mut source = Source::new(
        window.title.clone(),
        SourceKind::Window { window_id: window.hwnd as u32, title: window.title.clone() },
        (1280, 720),
    );
    (source.x, source.y, source.w, source.h) = (0.0, 0.0, 1280.0, 720.0);
    config.scenes[0].sources.push(source);
    config.active_scene = config.scenes[0].id;
    if let Err(error) = std::fs::create_dir_all(out_dir) {
        eprintln!("[nx-selftest] no pude crear {out_dir}: {error}");
        return 4;
    }
    let path = PathBuf::from(out_dir).join("config.json");
    match serde_json::to_string_pretty(&config).map_err(|e| e.to_string()).and_then(|json| std::fs::write(&path, json).map_err(|e| e.to_string())) {
        Ok(()) => {
            println!("[nx-selftest] perfil UI → {} (ventana «{}»)", path.display(), window.title);
            0
        }
        Err(error) => {
            eprintln!("[nx-selftest] no pude escribir el perfil: {error}");
            5
        }
    }
}
