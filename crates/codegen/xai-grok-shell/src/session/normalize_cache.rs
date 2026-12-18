//! Pass-through normalize cache stub (`moka` & `image` removed).

#![allow(dead_code, unused_variables)]

use std::borrow::Cow;
use std::sync::{Arc, LazyLock};

use bytes::Bytes;

use crate::session::image_normalize::ImageCompressionInfo;

#[derive(Debug, Clone)]
pub(crate) enum NormalizedEntry {
    Unchanged {
        bytes: Bytes,
        mime: Cow<'static, str>,
    },
    Compressed {
        bytes: Bytes,
        mime: Cow<'static, str>,
        info: ImageCompressionInfo,
    },
    ReEncodingOversized {
        bytes: Bytes,
        mime: Cow<'static, str>,
    },
}

#[derive(Debug, Clone, thiserror::Error)]
#[error("{0}")]
pub(crate) struct NormalizeError(pub String);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum HarnessVariant {
    Default,
    Cursor,
}

impl HarnessVariant {
    pub(crate) fn from_is_cursor(is_cursor: bool) -> Self {
        if is_cursor {
            Self::Cursor
        } else {
            Self::Default
        }
    }
}

pub(crate) struct NormalizeCache;

impl NormalizeCache {
    pub(crate) fn global() -> &'static Self {
        static INSTANCE: LazyLock<NormalizeCache> = LazyLock::new(|| NormalizeCache);
        &INSTANCE
    }

    pub(crate) fn with_capacity(_max_bytes: u64) -> Self {
        Self
    }

    pub(crate) fn set_enabled(&self, _enabled: bool) {}

    pub(crate) async fn get_or_try_insert_with<F, Fut>(
        &self,
        raw_bytes: Vec<u8>,
        _harness: HarnessVariant,
        compute: F,
    ) -> Result<NormalizedEntry, Arc<NormalizeError>>
    where
        F: FnOnce(Vec<u8>) -> Fut,
        Fut: std::future::Future<Output = Result<NormalizedEntry, NormalizeError>>,
    {
        compute(raw_bytes).await.map_err(Arc::new)
    }
}

pub(crate) async fn run_blocking<F, T>(work: F) -> Result<T, NormalizeError>
where
    F: FnOnce() -> Result<T, NormalizeError> + Send + 'static,
    T: Send + 'static,
{
    match tokio::task::spawn_blocking(work).await {
        Ok(r) => r,
        Err(e) => Err(NormalizeError(format!("join error: {e}"))),
    }
}
