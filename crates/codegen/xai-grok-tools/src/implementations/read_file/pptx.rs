//! Disabled PPTX reader stub (`zip` & `quick-xml` removed).

pub(crate) fn extract_pptx_text_from_bytes(_bytes: &[u8]) -> Result<String, String> {
    Err("PPTX file extraction is disabled in this lightweight build.".to_string())
}
