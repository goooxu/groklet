//! Legacy Chat Completions message reader (for loading saved JSONL sessions);
//! outbound Chat Completions API is disabled (OpenAI Responses API only).

#![allow(dead_code, unused_variables)]

use super::*;
use crate::types::ChatContentBlock;

impl From<ChatRequestMessage> for ConversationItem {
    fn from(msg: ChatRequestMessage) -> Self {
        match msg.role {
            Role::System => ConversationItem::System(SystemItem {
                content: Arc::<str>::from(msg.text_content()),
                synthetic_reason: SyntheticReason::Primary,
            }),
            Role::User => {
                let parts = msg
                    .content
                    .blocks()
                    .into_iter()
                    .map(|block| match block {
                        ChatContentBlock::Text { text } => ContentPart::Text {
                            text: Arc::<str>::from(text),
                        },
                        ChatContentBlock::ImageUrl { image_url } => ContentPart::Image {
                            url: Arc::<str>::from(image_url.url),
                        },
                    })
                    .collect();
                ConversationItem::User(UserItem {
                    content: parts,
                    synthetic_reason: SyntheticReason::Human,
                    cwd_generation: None,
                    prior_turn_interrupt: None,
                    prompt_index: None,
                })
            }
            Role::Assistant => {
                let content = msg.text_content();
                let model_id = msg.model_id;
                let tool_calls: Vec<ToolCall> = msg
                    .tool_calls
                    .into_iter()
                    .map(|tc| ToolCall {
                        id: Arc::<str>::from(tc.id.unwrap_or_default()),
                        name: tc.function.name,
                        arguments: Arc::<str>::from(tc.function.arguments),
                    })
                    .collect();
                ConversationItem::Assistant(AssistantItem {
                    content: Arc::<str>::from(content),
                    tool_calls,
                    model_id,
                    model_fingerprint: None,
                    reasoning_effort: None,
                })
            }
            Role::Tool => {
                let content = msg.text_content();
                ConversationItem::ToolResult(ToolResultItem {
                    tool_call_id: msg.tool_call_id.unwrap_or_default(),
                    content: Arc::<str>::from(content),
                    images: Vec::new(),
                })
            }
        }
    }
}

pub fn conversation_item_to_chat_message(_item: ConversationItem) -> ChatRequestMessage {
    ChatRequestMessage::user("")
}

pub fn conversation_to_chat_messages(_items: Vec<ConversationItem>) -> Vec<ChatRequestMessage> {
    Vec::new()
}
