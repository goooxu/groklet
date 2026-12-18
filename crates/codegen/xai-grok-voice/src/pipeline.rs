use tokio::sync::mpsc;

use crate::auth::SharedVoiceAuth;
use crate::config::VoiceConfig;
use crate::event::{TaggedVoiceEvent, VoiceEvent, VoiceSessionId};
use crate::transcriber::SharedClipTranscriber;

#[derive(Debug, PartialEq, Eq)]
pub enum VoiceCommand {
    PttPress { session: VoiceSessionId },
    PttRelease,
    Abort,
    Shutdown,
}

#[derive(Debug, Clone)]
pub struct SttRoutes {
    pub auth: SharedVoiceAuth,
    pub clip_transcriber: Option<SharedClipTranscriber>,
}

pub async fn run_voice_pipeline(
    _config: VoiceConfig,
    _routes: SttRoutes,
    mut cmd_rx: mpsc::Receiver<VoiceCommand>,
    event_tx: mpsc::Sender<TaggedVoiceEvent>,
) {
    while let Some(cmd) = cmd_rx.recv().await {
        match cmd {
            VoiceCommand::Shutdown => break,
            VoiceCommand::PttPress { session } => {
                let _ = event_tx
                    .send(TaggedVoiceEvent {
                        session,
                        event: VoiceEvent::Error {
                            message: "Voice dictation is disabled in this lightweight build"
                                .to_string(),
                            hint: None,
                        },
                    })
                    .await;
            }
            VoiceCommand::PttRelease | VoiceCommand::Abort => {}
        }
    }
}
