// SPDX-License-Identifier: GPL-3.0-or-later
//! Honest counters for native presentation, repeats, drops, fallbacks,
//! GPU waits, and queue-to-present latency.

/// Cumulative presentation metrics since creation or [`Self::reset`].
///
/// Repeated frames (e.g. a 30 FPS game shown on two 60 Hz refreshes) and
/// fallback frames (CPU-drawn video, disabled renderer, error) never
/// increment [`Self::presented_native`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PresentCounters {
    /// Distinct native frames presented for the first time.
    pub presented_native: u64,
    /// Intermediate refreshes displaying an already-presented native frame.
    pub repeated: u64,
    /// Superseded unpresented frames dropped (newest-frame-wins) or rejected
    /// as late/out-of-order.
    pub dropped: u64,
    /// Duplicate frame IDs ignored on arrival or skipped at presentation.
    pub duplicates: u64,
    /// Display passes showing Sony's fallback picture instead of a native frame.
    pub fallback: u64,
    /// Number of times the presenter had to wait on a GPU fence.
    pub gpu_wait_count: u64,
    /// Total microseconds spent waiting on GPU fences.
    pub gpu_wait_us_total: u64,
    /// Worst single GPU fence wait observed (microseconds).
    pub gpu_wait_us_max: u64,
    /// Most recent capture-to-present latency (microseconds).
    pub queue_latency_us_last: u64,
    /// Maximum capture-to-present latency observed (microseconds).
    pub queue_latency_us_max: u64,
    /// Frame ID most recently presented natively (`None` before first native frame).
    pub last_presented_frame_id: Option<u32>,
    /// Current number of slots whose GPU fence has not yet completed.
    pub in_flight_depth: usize,
    /// Peak in-flight GPU depth observed.
    pub in_flight_depth_max: usize,
}

impl PresentCounters {
    pub const fn new() -> Self {
        Self {
            presented_native: 0,
            repeated: 0,
            dropped: 0,
            duplicates: 0,
            fallback: 0,
            gpu_wait_count: 0,
            gpu_wait_us_total: 0,
            gpu_wait_us_max: 0,
            queue_latency_us_last: 0,
            queue_latency_us_max: 0,
            last_presented_frame_id: None,
            in_flight_depth: 0,
            in_flight_depth_max: 0,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    #[inline]
    pub fn record_native(&mut self, frame_id: u32, latency_us: u64) {
        self.presented_native = self.presented_native.saturating_add(1);
        self.last_presented_frame_id = Some(frame_id);
        self.queue_latency_us_last = latency_us;
        if latency_us > self.queue_latency_us_max {
            self.queue_latency_us_max = latency_us;
        }
    }

    #[inline]
    pub fn record_repeat(&mut self) {
        self.repeated = self.repeated.saturating_add(1);
    }

    #[inline]
    pub fn record_drop(&mut self) {
        self.dropped = self.dropped.saturating_add(1);
    }

    #[inline]
    pub fn record_duplicate(&mut self) {
        self.duplicates = self.duplicates.saturating_add(1);
    }

    #[inline]
    pub fn record_fallback(&mut self) {
        self.fallback = self.fallback.saturating_add(1);
    }

    #[inline]
    pub fn record_gpu_wait(&mut self, wait_us: u64) {
        self.gpu_wait_count = self.gpu_wait_count.saturating_add(1);
        self.gpu_wait_us_total = self.gpu_wait_us_total.saturating_add(wait_us);
        if wait_us > self.gpu_wait_us_max {
            self.gpu_wait_us_max = wait_us;
        }
    }

    #[inline]
    pub fn note_in_flight(&mut self, depth: usize) {
        self.in_flight_depth = depth;
        if depth > self.in_flight_depth_max {
            self.in_flight_depth_max = depth;
        }
    }
}
