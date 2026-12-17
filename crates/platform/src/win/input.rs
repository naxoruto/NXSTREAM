//! Botones extra del ratón. Aún sin gancho global: la interfaz compila y
//! muestra la configuración; capturar XBUTTON1/2 con `WH_MOUSE_LL` entra con
//! la capa de entrada de Windows.

/// Primer botón que se puede asignar. Mismo número que en la implementación macOS.
pub const FIRST_EXTRA_BUTTON: i64 = 2;

pub struct MouseButtonHook {
    #[allow(dead_code)]
    on_press: Box<dyn Fn(i64) + Send + 'static>,
}

impl MouseButtonHook {
    pub fn start(on_press: impl Fn(i64) + Send + 'static) -> Self {
        Self { on_press: Box::new(on_press) }
    }

    pub fn set_buttons(&self, _buttons: impl IntoIterator<Item = i64>) {}

    pub fn set_learning(&self, _on: bool) {}
}

pub fn has_permission() -> bool {
    true
}

pub const PERMISSION_SETTINGS_URL: &str = "";

pub fn request_permission() {}
