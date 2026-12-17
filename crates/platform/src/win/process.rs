//! Hilos del sistema para Windows.

/// Lanza `work` en un hilo con nombre, sin esperar a que termine.
pub fn spawn_detached(name: &str, work: impl FnOnce() + Send + 'static) {
    if let Err(error) = std::thread::Builder::new().name(name.to_string()).spawn(work) {
        eprintln!("[WARN] No se pudo crear el hilo {name}: {error}");
    }
}
