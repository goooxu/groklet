//! Disabled voice dictation stub (audio capture and STT stripped).

#![deny(clippy::indexing_slicing)]

pub mod auth;
pub mod config;
pub mod error;
pub mod event;
pub mod language;
pub mod pipeline;
pub mod probe;
pub mod transcriber;

pub use auth::{SharedVoiceAuth, StaticVoiceAuth, VoiceAuthError, VoiceAuthProvider};
pub use config::VoiceConfig;
pub use error::VoiceError;
pub use event::{TaggedVoiceEvent, VoiceEvent, VoiceRoute, VoiceSessionId};
pub use language::{
    STT_LANGUAGE_AUTO, STT_LANGUAGE_DEFAULT, STT_LANGUAGES, SttLanguage, canonicalize_stt_language,
    language_for_api, stt_language_by_code,
};
pub use pipeline::{SttRoutes, VoiceCommand, run_voice_pipeline};
pub use probe::{
    InputDeviceInfo, VoiceProbeOptions, VoiceProbeReport, format_probe_report, input_device_info,
    run_mic_only_probe, run_streaming_probe,
};
pub use transcriber::{
    AudioClip, ClipTranscriber, FINAL_TIMEOUT, SharedClipTranscriber, TranscribeError,
};

pub const AUDIO_SUPPORTED: bool = false;
pub const MIC_CAPTURE_SUBCOMMAND: &str = "__mic-capture";

pub fn maybe_run_capture_subprocess() -> Option<i32> {
    None
}
