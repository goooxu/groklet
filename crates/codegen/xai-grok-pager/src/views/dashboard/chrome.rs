//! Disabled dashboard chrome stub.

#[derive(Debug, Clone, Copy)]
pub struct HeaderUpgradeCta<'a> {
    pub label: &'a str,
    pub caption: Option<&'a str>,
    pub pinned: bool,
}
