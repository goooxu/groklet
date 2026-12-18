use crate::auth::SharedVoiceAuth;
use crate::config::VoiceConfig;
use crate::error::VoiceError;

#[derive(Debug, Clone)]
pub struct VoiceProbeOptions {
    pub config: VoiceConfig,
    pub auth: SharedVoiceAuth,
    pub capture_secs: u32,
}

#[derive(Debug, Default)]
pub struct VoiceProbeReport {
    pub pcm_bytes: usize,
    pub stt_log: Vec<String>,
    pub transcript: Option<String>,
}

pub async fn run_streaming_probe(
    _opts: VoiceProbeOptions,
) -> Result<VoiceProbeReport, VoiceError> {
    Err(VoiceError::Config(
        "voice dictation is disabled in this lightweight build".into(),
    ))
}

pub fn run_mic_only_probe(_sample_rate: u32, _seconds: u32) -> Result<(usize, u32), VoiceError> {
    Err(VoiceError::Config(
        "voice dictation is disabled in this lightweight build".into(),
    ))
}

#[derive(Debug, Clone)]
pub struct InputDeviceInfo {
    pub name: String,
    pub detail: String,
}

pub fn input_device_info() -> Result<InputDeviceInfo, VoiceError> {
    Err(VoiceError::Config(
        "voice dictation is disabled in this lightweight build".into(),
    ))
}

pub fn mic_fix_help() -> &'static str {
    "Voice dictation is disabled in this lightweight build."
}

pub fn format_probe_report(_report: &VoiceProbeReport) -> String {
    "Voice dictation is disabled in this lightweight build.\n".to_string()
}
