//! Disabled memory carryover stub.

use std::path::Path;

use crate::session::memory::MemoryStorage;

pub(crate) async fn carry_over_legacy_memory_into_v2(
    _storage: &MemoryStorage,
    _legacy_root: &Path,
) {
}
