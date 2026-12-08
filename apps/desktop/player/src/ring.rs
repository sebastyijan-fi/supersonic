//! A queue of samples between the thread that decodes and the sound
//! device's callback, which must never wait for a lock.

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

/// One writer, one reader.
pub struct Ring {
    slots: Box<[AtomicU32]>,
    /// Samples ever written.
    written: AtomicUsize,
    /// Samples ever read.
    read: AtomicUsize,
}

impl Ring {
    /// A ring for `capacity` samples, which must be a power of two.
    pub fn new(capacity: usize) -> Self {
        assert!(capacity.is_power_of_two());
        Self {
            slots: (0..capacity).map(|_| AtomicU32::new(0)).collect(),
            written: AtomicUsize::new(0),
            read: AtomicUsize::new(0),
        }
    }

    /// How many samples are waiting.
    pub fn len(&self) -> usize {
        self.written
            .load(Ordering::Acquire)
            .wrapping_sub(self.read.load(Ordering::Acquire))
    }

    /// Whether none is.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// How many more fit.
    pub fn room(&self) -> usize {
        self.slots.len() - self.len()
    }

    /// The writer: adds as many of `samples` as fit, and says how many.
    pub fn push(&self, samples: &[f32]) -> usize {
        let count = samples.len().min(self.room());
        let start = self.written.load(Ordering::Relaxed);
        let mask = self.slots.len() - 1;
        for (index, sample) in samples[..count].iter().enumerate() {
            self.slots[start.wrapping_add(index) & mask].store(sample.to_bits(), Ordering::Relaxed);
        }
        self.written
            .store(start.wrapping_add(count), Ordering::Release);
        count
    }

    /// The reader: takes up to `out.len()` samples, and says how many.
    pub fn pop(&self, out: &mut [f32]) -> usize {
        let count = out.len().min(self.len());
        let start = self.read.load(Ordering::Relaxed);
        let mask = self.slots.len() - 1;
        for (index, sample) in out[..count].iter_mut().enumerate() {
            let bits = self.slots[start.wrapping_add(index) & mask].load(Ordering::Relaxed);
            *sample = f32::from_bits(bits);
        }
        self.read
            .store(start.wrapping_add(count), Ordering::Release);
        count
    }

    /// The reader: throws away everything waiting.
    pub fn clear(&self) {
        self.read
            .store(self.written.load(Ordering::Acquire), Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_come_out_in_order_and_the_ring_wraps() {
        let ring = Ring::new(8);
        assert_eq!(ring.push(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]), 6);
        let mut out = [0.0; 4];
        assert_eq!(ring.pop(&mut out), 4);
        assert_eq!(out, [1.0, 2.0, 3.0, 4.0]);
        // Only six fit now; the rest is refused, not overwritten.
        assert_eq!(ring.push(&[7.0; 10]), 6);
        assert_eq!(ring.len(), 8);
        let mut out = [0.0; 16];
        assert_eq!(ring.pop(&mut out), 8);
        assert_eq!(&out[..3], &[5.0, 6.0, 7.0]);
        assert!(ring.is_empty());
        ring.push(&[1.0; 5]);
        ring.clear();
        assert!(ring.is_empty());
        assert_eq!(ring.room(), 8);
    }
}
