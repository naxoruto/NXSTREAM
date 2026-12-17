//! Audio del motor Windows. De momento, la forma mínima que usa la interfaz.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

pub struct AudioInput {
    live: AtomicBool,
}

impl Default for AudioInput {
    fn default() -> Self {
        Self { live: AtomicBool::new(false) }
    }
}

impl AudioInput {
    pub fn is_live(&self) -> bool {
        self.live.load(Ordering::Relaxed)
    }

    pub fn set_live(&self, live: bool) {
        self.live.store(live, Ordering::Relaxed);
    }
}

pub struct Mixer {
    pub mic: Arc<AudioInput>,
    pub system: Arc<AudioInput>,
}

impl Mixer {
    pub fn new() -> Self {
        Self { mic: Arc::new(AudioInput::default()), system: Arc::new(AudioInput::default()) }
    }
}

impl Default for Mixer {
    fn default() -> Self {
        Self::new()
    }
}
