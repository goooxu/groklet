//! Zero-dependency no-op Prometheus metrics stub (`prometheus` & `protobuf` removed).

#![allow(dead_code, unused_variables)]

#[derive(Debug, Default, Clone, Copy)]
pub struct IntCounter;

impl IntCounter {
    pub fn inc(&self) {}
    pub fn inc_by(&self, _v: u64) {}
    pub fn get(&self) -> u64 { 0 }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct IntCounterVec;

impl IntCounterVec {
    pub fn with_label_values(&self, _vals: &[&str]) -> IntCounter { IntCounter }
    pub fn get_metric_with_label_values(&self, _vals: &[&str]) -> Result<IntCounter, ()> { Ok(IntCounter) }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct IntGauge;

impl IntGauge {
    pub fn inc(&self) {}
    pub fn dec(&self) {}
    pub fn set(&self, _v: i64) {}
    pub fn add(&self, _v: i64) {}
    pub fn sub(&self, _v: i64) {}
    pub fn get(&self) -> i64 { 0 }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct Histogram;

impl Histogram {
    pub fn observe(&self, _v: f64) {}
    pub fn get_sample_count(&self) -> u64 { 0 }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct HistogramVec;

impl HistogramVec {
    pub fn with_label_values(&self, _vals: &[&str]) -> Histogram { Histogram }
}

pub fn exponential_buckets(_start: f64, _factor: f64, _count: usize) -> Result<Vec<f64>, &'static str> {
    Ok(Vec::new())
}

macro_rules! register_int_counter {
    ($($tt:tt)*) => { Ok::<$crate::prom_stub::IntCounter, &'static str>($crate::prom_stub::IntCounter) };
}
macro_rules! register_int_counter_vec {
    ($($tt:tt)*) => { Ok::<$crate::prom_stub::IntCounterVec, &'static str>($crate::prom_stub::IntCounterVec) };
}
macro_rules! register_int_gauge {
    ($($tt:tt)*) => { Ok::<$crate::prom_stub::IntGauge, &'static str>($crate::prom_stub::IntGauge) };
}
macro_rules! register_histogram {
    ($($tt:tt)*) => { Ok::<$crate::prom_stub::Histogram, &'static str>($crate::prom_stub::Histogram) };
}
macro_rules! register_histogram_vec {
    ($($tt:tt)*) => { Ok::<$crate::prom_stub::HistogramVec, &'static str>($crate::prom_stub::HistogramVec) };
}

pub(crate) use {
    register_histogram, register_histogram_vec, register_int_counter, register_int_counter_vec,
    register_int_gauge,
};
