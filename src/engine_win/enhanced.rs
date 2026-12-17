//! Estado de Twitch Enhanced Broadcasting. La interfaz ya lo pinta; Windows
//! todavía no lo implementa.

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EnhancedState {
    Preparing,
    Active { summary: String, warning: Option<String> },
    Fallback(String),
}
