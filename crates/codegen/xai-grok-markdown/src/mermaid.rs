//! Disabled Mermaid ASCII diagram renderer stub (fenced mermaid blocks fall back to code blocks).

#![allow(dead_code, unused_variables)]

use ratatui::style::Style;
use ratatui::text::Line;

#[derive(Clone, Copy)]
pub(crate) struct MermaidStyles {
    pub border: Style,
    pub node_text: Style,
    pub edge: Style,
    pub edge_label: Style,
    pub title: Style,
}

pub(crate) struct MermaidArt {
    pub styled_lines: Vec<Line<'static>>,
    pub plain_lines: Vec<String>,
}

pub(crate) fn render(
    _src: &str,
    _styles: &MermaidStyles,
    _max_width: Option<usize>,
) -> Option<MermaidArt> {
    None
}
