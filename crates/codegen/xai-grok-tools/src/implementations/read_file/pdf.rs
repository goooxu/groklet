//! Disabled PDF extraction stub (pdf_oxide stripped); retains shared `run_document_extraction` helper.

use std::fmt::Write as _;

use crate::types::output::{FileContent, ReadFileOutput};

use super::metadata::is_pdf_magic;

pub const MAX_PDF_BYTES: usize = 50 * 1024 * 1024;
pub const PDF_PROCESS_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);
pub const PDF_MAX_PAGES_PER_READ: usize = 20;

/// Shared async wrapper for document extraction (PPTX, etc.).
pub async fn run_document_extraction<F>(
    file_bytes: Vec<u8>,
    path: &std::path::Path,
    format_label: &str,
    max_bytes: usize,
    timeout: std::time::Duration,
    extract_fn: F,
) -> Result<ReadFileOutput, xai_tool_runtime::ToolError>
where
    F: FnOnce(Vec<u8>) -> Result<ReadFileOutput, String> + Send + 'static,
{
    if file_bytes.len() > max_bytes {
        return Ok(ReadFileOutput::FileReadError(format!(
            "{format_label} file is {:.1} MB, exceeds the {:.0} MB limit.",
            file_bytes.len() as f64 / 1_048_576.0,
            max_bytes as f64 / 1_048_576.0,
        )));
    }

    let result = tokio::time::timeout(
        timeout,
        tokio::task::spawn_blocking(move || {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| extract_fn(file_bytes)))
        }),
    )
    .await;

    match result {
        Ok(Ok(Ok(Ok(mut output)))) => {
            if let ReadFileOutput::FileContent(ref mut fc) = output {
                fc.absolute_path = path.to_path_buf();
            }
            Ok(output)
        }
        Err(_elapsed) => Ok(ReadFileOutput::FileReadError(format!(
            "{format_label} processing timed out after {}s: {}",
            timeout.as_secs(),
            path.display()
        ))),
        Ok(Ok(Ok(Err(e)))) => Ok(ReadFileOutput::FileReadError(e)),
        Ok(Ok(Err(_panic))) => Ok(ReadFileOutput::FileReadError(format!(
            "{format_label} processing failed (internal error): {}",
            path.display()
        ))),
        Ok(Err(e)) => Ok(ReadFileOutput::FileReadError(format!(
            "{format_label} processing failed: {}",
            e
        ))),
    }
}

pub(crate) async fn handle_pdf(
    _file_bytes: Vec<u8>,
    path: &std::path::Path,
    _pages: Option<String>,
    _format: Option<&str>,
) -> Result<ReadFileOutput, xai_tool_runtime::ToolError> {
    Ok(ReadFileOutput::FileReadError(format!(
        "PDF reading is disabled in this lightweight build: {}",
        path.display()
    )))
}

pub fn parse_page_range(spec: &str, page_count: usize) -> Result<Vec<usize>, String> {
    let mut pages = Vec::new();
    for part in spec.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        if let Some((start_s, end_s)) = part.split_once('-') {
            let start: usize = start_s
                .trim()
                .parse()
                .map_err(|_| format!("Invalid page range: '{part}'"))?;
            let end: usize = end_s
                .trim()
                .parse()
                .map_err(|_| format!("Invalid page range: '{part}'"))?;
            if start == 0 || end == 0 || start > end || end > page_count {
                return Err(format!("Page range '{part}' out of bounds (1..={page_count})"));
            }
            for p in start..=end {
                pages.push(p - 1);
            }
        } else {
            let p: usize = part
                .parse()
                .map_err(|_| format!("Invalid page number: '{part}'"))?;
            if p == 0 || p > page_count {
                return Err(format!("Page {p} out of bounds (1..={page_count})"));
            }
            pages.push(p - 1);
        }
    }
    pages.sort_unstable();
    pages.dedup();
    Ok(pages)
}

pub fn raw_text_to_file_content(text: String) -> ReadFileOutput {
    let total_lines = text.matches('\n').count() + 1;
    let mut content = String::new();
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            content.push('\n');
        }
        write!(&mut content, "{}\u{2192}{line}", i + 1).ok();
    }

    ReadFileOutput::FileContent(FileContent {
        content,
        content_concise: None,
        absolute_path: std::path::PathBuf::new(),
        offset: None,
        limit: None,
        raw_output: text,
        total_lines,
        extracted_images: Vec::new(),
    })
}

pub fn extract_pdf_plain_text_cursor(_bytes: Vec<u8>) -> Result<String, String> {
    Err("PDF reading is disabled in this lightweight build".to_string())
}

pub fn is_pdf_file(file_bytes: &[u8], extension: &str) -> bool {
    extension.eq_ignore_ascii_case("pdf") || is_pdf_magic(file_bytes)
}

pub fn make_test_pdf(_page_texts: &[&str]) -> Vec<u8> {
    b"%PDF-1.4\n%%EOF\n".to_vec()
}
