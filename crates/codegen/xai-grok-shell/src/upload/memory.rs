//! Disabled memory state cloud upload stub (memory & cloud upload stripped).

use super::turn::{PromptTraceContext, UploadWait};

pub(crate) async fn upload_memory_state(_ctx: &PromptTraceContext, _wait: UploadWait) {}
