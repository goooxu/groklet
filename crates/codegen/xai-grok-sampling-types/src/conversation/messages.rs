//! Disabled Anthropic Messages conversation converter stub (OpenAI Responses API only).

#![allow(dead_code, unused_variables)]

use super::ConversationRequest;

pub fn build_messages_request(_req: &ConversationRequest) -> crate::messages::MessagesRequest {
    crate::messages::MessagesRequest {
        model: String::new(),
        max_tokens: 1,
        messages: Vec::new(),
        system: None,
        tools: None,
        tool_choice: None,
        temperature: None,
        top_p: None,
        top_k: None,
        stop_sequences: None,
        stream: Some(true),
        metadata: None,
        thinking: None,
        output_config: None,
    }
}
