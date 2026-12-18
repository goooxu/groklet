//! Lightweight local-only tracing helpers (`fastrace` and OTLP exporters removed).

#![allow(dead_code, unused_variables)]

pub mod tokio {
    use std::future::Future;
    use ::tokio::task::JoinHandle;
    use tracing::{Instrument, Span};

    pub fn spawn_traced<F>(future: F) -> JoinHandle<F::Output>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        ::tokio::spawn(future.instrument(Span::current()))
    }
}

pub mod http_client {
    use http::HeaderMap;

    pub fn attach_trace_to_http_request(_headers: &mut HeaderMap) {}
}

pub mod fastrace {
    use std::borrow::Cow;

    pub mod collector {
        #[derive(Debug, Clone, Copy, Default)]
        pub struct SpanContext;

        impl SpanContext {
            pub fn random() -> Self { Self }
            pub fn current_local_parent() -> Option<Self> { None }
            pub fn decode_w3c_traceparent(_s: &str) -> Option<Self> { None }
            pub fn encode_w3c_traceparent(&self) -> String { String::new() }
        }
    }

    pub mod local {
        #[derive(Debug, Default)]
        pub struct LocalSpan;

        impl LocalSpan {
            pub fn enter_with_local_parent(_name: impl Into<std::borrow::Cow<'static, str>>) -> Self {
                Self
            }
            pub fn with_property<K, V>(self, _f: impl FnOnce() -> (K, V)) -> Self { self }
            pub fn with_properties<I, K, V>(self, _f: impl FnOnce() -> I) -> Self
            where
                I: IntoIterator<Item = (K, V)>,
            {
                self
            }
        }
    }

    #[derive(Debug, Default)]
    pub struct Span;

    impl Span {
        pub fn noop() -> Self { Self }
        pub fn root(_name: impl Into<Cow<'static, str>>, _parent: collector::SpanContext) -> Self { Self }
        pub fn enter_with_local_parent(_name: impl Into<Cow<'static, str>>) -> Self { Self }
        pub fn with_property<K, V>(self, _f: impl FnOnce() -> (K, V)) -> Self { self }
        pub fn with_properties<I, K, V>(self, _f: impl FnOnce() -> I) -> Self
        where
            I: IntoIterator<Item = (K, V)>,
        {
            self
        }
    }

    pub mod future {
        use std::future::Future;
        use super::Span;

        pub trait FutureExt: Future + Sized {
            fn in_span(self, _span: Span) -> Self {
                self
            }
        }

        impl<F: Future> FutureExt for F {}
    }

    pub fn flush() {}

    pub fn init_fastrace(
        _endpoint: String,
        _name: String,
        _resource_attributes: impl IntoIterator<Item = (String, String)>,
    ) -> Result<(), String> {
        Ok(())
    }

    pub fn local_or_random_span_ctx() -> collector::SpanContext {
        collector::SpanContext
    }

    pub fn enter_span_with_traceparent(
        _name: impl Into<Cow<'static, str>>,
        _traceparent: &str,
    ) -> Span {
        Span
    }
}

pub use fastrace::*;
pub use http_client::attach_trace_to_http_request;
