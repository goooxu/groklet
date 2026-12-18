//! Disabled third-party plugin hooks adapter stub.
//! Direct local hooks (`~/.grok/hooks`, `.grok/hooks`) remain 100% active via `base`.

#![allow(dead_code, unused_variables)]

use std::sync::Arc;
use xai_grok_hooks::config::HookSpec;
use xai_grok_hooks::discovery::HookRegistry;

use super::registry::PluginRegistry;

pub fn active_plugin_hook_specs(_registry: &PluginRegistry) -> Vec<HookSpec> {
    Vec::new()
}

pub enum PluginHookSource<'a> {
    Registry(Option<&'a PluginRegistry>),
    Parent,
}

pub fn with_plugin_hooks(
    base: Option<Arc<HookRegistry>>,
    _source: PluginHookSource<'_>,
) -> Option<Arc<HookRegistry>> {
    base
}

pub fn replace_plugin_hooks(
    base: Option<Arc<HookRegistry>>,
    _specs: Vec<HookSpec>,
) -> Option<Arc<HookRegistry>> {
    base
}
