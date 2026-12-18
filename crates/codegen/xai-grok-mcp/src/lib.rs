//! Disabled MCP stub (rmcp, reqwest 0.13, and OAuth stripped).

#![allow(dead_code, unused_imports, unused_variables)]
#![deny(clippy::indexing_slicing)]

pub mod rmcp_stub;
pub use rmcp_stub as rmcp;

pub mod acp_transport;
pub mod credentials;
pub mod elicitation;
mod generation;
pub mod liveness;
pub mod oauth_config;
pub mod owned_clients;
pub mod servers;
pub mod shared_mcp_state;
mod tool_name;
pub mod wire;
