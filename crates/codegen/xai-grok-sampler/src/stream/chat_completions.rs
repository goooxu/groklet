//! Disabled Chat Completions stream decoder stub (OpenAI Responses API only).

#![allow(dead_code, unused_variables)]

use std::time::Duration;

use futures_util::stream::{BoxStream, Stream};
use xai_grok_sampling_types::{ChatCompletionChunk, ResponseModelMetadata, SamplingError};

use crate::events::{SamplingErrorInfo, SamplingEvent};
use crate::types::RequestId;

pub fn stream_chat_completions<'a>(
    _raw_stream: BoxStream<'a, Result<ChatCompletionChunk, SamplingError>>,
    _model_metadata: Option<ResponseModelMetadata>,
    request_id: RequestId,
    _idle_timeout: Duration,
) -> impl Stream<Item = SamplingEvent> + Send + 'a {
    async_stream::stream! {
        let err = SamplingError::InvalidConfiguration(
            "Only OpenAI Responses API is supported in this lightweight build.",
        );
        yield SamplingEvent::Failed {
            request_id,
            error: SamplingErrorInfo::from(&err),
        };
    }
}
