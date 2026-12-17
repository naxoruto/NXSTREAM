//! Estado de la GPU para la barra de estado. Tipos y diagnóstico mínimo para
//! que la interfaz compile y abra; las métricas reales llegan con D3D11/NVENC.

use crate::config::EncoderKind;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Renderer {
    #[default]
    Pending,
    Metal { name: String, registry_id: u64 },
    Failed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Thermal {
    #[default]
    Nominal,
    Fair,
    Serious,
    Critical,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EncoderStatus {
    pub canvas: crate::config::Canvas,
    pub kind: EncoderKind,
    pub hardware: Option<bool>,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GpuStats {
    pub renderer: Renderer,
    pub utilization: Option<f32>,
    pub utilization_avg: Option<f32>,
    pub thermal: Thermal,
    pub low_power_mode: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Ok,
    Warn,
    Bad,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fix {
    UseHardwareEncoder,
    OpenBatterySettings,
    OpenVideoSettings,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub level: Level,
    pub title: String,
    pub why: String,
    pub fix: String,
    pub action: Option<Fix>,
}

pub const BUSY_PERCENT: f32 = 90.;

pub fn diagnose(
    _gpu: &GpuStats,
    _encoders: &[EncoderStatus],
    _configured: EncoderKind,
    _frames_lagged: u64,
) -> Vec<Finding> {
    Vec::new()
}

pub fn level(findings: &[Finding]) -> Level {
    findings.iter().map(|f| f.level).max().unwrap_or(Level::Ok)
}
