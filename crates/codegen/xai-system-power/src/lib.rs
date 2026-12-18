//! Disabled system-power stub (zbus/IOKit/Win32 power hooks stripped).

#![deny(clippy::indexing_slicing)]

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerEvent {
    WillSleep,
    DidWake,
}

pub type PowerCallback = Box<dyn Fn(PowerEvent) + Send + Sync + 'static>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerState {
    FullWake,
    DarkWake,
    Unknown,
}

pub fn current_power_state() -> PowerState {
    PowerState::Unknown
}

#[must_use]
pub fn hold_awake(_reason: &str) -> Option<SleepAssertion> {
    None
}

#[derive(Debug)]
pub struct SleepAssertion;

pub struct SystemPowerListener;

impl SystemPowerListener {
    pub fn start<F>(_callback: F) -> Option<Self>
    where
        F: Fn(PowerEvent) + Send + Sync + 'static,
    {
        None
    }
}
