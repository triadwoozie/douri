//! Scalar control ports shared by the main-thread and DSP sides of an instance.

use crate::ParamInfo;
use std::sync::atomic::{AtomicU32, Ordering};

pub(crate) struct Parameters {
    info: Vec<ParamInfo>,
    positions: Vec<AtomicU32>,
}

impl Parameters {
    pub(crate) fn new(info: Vec<ParamInfo>) -> Self {
        let positions = info
            .iter()
            .map(|p| AtomicU32::new(p.default.to_bits()))
            .collect();
        Self { info, positions }
    }

    pub(crate) fn info(&self) -> Vec<ParamInfo> {
        self.info.clone()
    }

    pub(crate) fn get(&self, index: usize) -> f32 {
        self.positions
            .get(index)
            .map_or(0.0, |v| f32::from_bits(v.load(Ordering::Relaxed)))
    }

    pub(crate) fn set(&self, index: usize, value: f32) {
        if let Some(v) = self.positions.get(index).filter(|_| value.is_finite()) {
            v.store(value.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
        }
    }

    pub(crate) fn save(&self) -> Vec<u8> {
        let mut bytes = b"PN01".to_vec();
        for i in 0..self.positions.len() {
            bytes.extend_from_slice(&self.get(i).to_le_bytes());
        }
        bytes
    }

    pub(crate) fn restore(&self, bytes: &[u8]) -> bool {
        let Some(bytes) = bytes.strip_prefix(b"PN01") else {
            return false;
        };
        let (chunks, remainder) = bytes.as_chunks::<4>();
        let values = || chunks.iter().copied().map(f32::from_le_bytes);
        if !remainder.is_empty()
            || chunks.len() != self.positions.len()
            || !values().all(|v| (0.0..=1.0).contains(&v))
        {
            return false;
        }
        for (i, value) in values().enumerate() {
            self.set(i, value);
        }
        true
    }
}
