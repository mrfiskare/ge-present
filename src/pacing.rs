// SPDX-License-Identifier: GPL-3.0-or-later
//! VSync pacing, newest-frame-wins presentation selection, bounded hold,
//! and honest native/repeat/fallback classification.

use crate::counters::PresentCounters;
use crate::lifecycle::{Acquire, BufferPool, SlotState, DEFAULT_SLOTS};

/// One PSP LCD refresh at 59.94 Hz (microseconds).
pub const PSP_LCD_PERIOD_US: u64 = 16_683;
/// Wait for a due frame once this long has elapsed since the previous new frame.
pub const FRAME_DUE_US: u64 = 12_000;
/// Bounded wait before a display pass gives up waiting for a new frame (us).
pub const FRAME_WAIT_US: u32 = 5_000;
/// Maximum number of consecutive refreshes a stale native picture may be held
/// before falling back to Sony's picture.
pub const MAX_HELD_REFRESHES: u32 = 2;

/// Tuning parameters for [`Presenter`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PacingConfig {
    /// Display refresh period (59.94 Hz default = 16,683 us).
    pub refresh_period_us: u64,
    /// Time after previous new frame before display waits for the next one.
    pub frame_due_us: u64,
    /// Maximum bounded wait for an incoming frame (microseconds).
    pub frame_wait_us: u32,
    /// Maximum refreshes to hold a native frame when a newer frame is late/blocked.
    pub max_held_refreshes: u32,
    /// Maximum simultaneous in-flight GPU frames (bounded latency).
    pub max_in_flight: usize,
}

impl Default for PacingConfig {
    fn default() -> Self {
        Self {
            refresh_period_us: PSP_LCD_PERIOD_US,
            frame_due_us: FRAME_DUE_US,
            frame_wait_us: FRAME_WAIT_US,
            max_held_refreshes: MAX_HELD_REFRESHES,
            max_in_flight: 2,
        }
    }
}

/// Active presentation mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Native,
    Disabled,
    Suspended,
    SystemOverlay,
}

/// Incoming frame availability for a display pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameInput {
    /// A new completed native frame candidate arrived.
    Native { frame_id: u32, captured_us: u64 },
    /// The newest frame must show Sony's picture (e.g., CPU-drawn movie/video).
    Fallback { frame_id: u32 },
    /// No new frame arrived since the last display pass.
    Unavailable,
}

/// Action selected for a single display pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresentAction {
    /// Show a newly completed native frame from `slot`.
    PresentNew { slot: usize, frame_id: u32 },
    /// Repeat the already-presented native frame from `slot`.
    /// Does NOT count as a new native frame.
    Repeat { slot: usize, frame_id: u32 },
    /// Show Sony's original framebuffer (fallback).
    Fallback,
}

/// Result of calling [`Presenter::tick`] at a VSync / display pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PacingDecision {
    pub action: PresentAction,
    /// Non-zero when the display thread should record a GPU wait before submitting.
    pub wait_fence: Option<u32>,
}

/// Computes the bounded wait budget (us) for a display pass before timing out.
#[inline]
pub fn wait_budget_us(now_us: u64, last_new_frame_us: u64, cfg: &PacingConfig) -> u32 {
    if now_us.wrapping_sub(last_new_frame_us) > cfg.frame_due_us {
        cfg.frame_wait_us
    } else {
        0
    }
}

/// Stateful, `no_std` presenter combining [`BufferPool`] lifetime tracking,
/// honest frame classification, and bounded hold / latency control.
pub struct Presenter<const N: usize = DEFAULT_SLOTS> {
    config: PacingConfig,
    pool: BufferPool<N>,
    counters: PresentCounters,
    mode: Mode,
    last_new_frame_us: u64,
    last_native_frame_id: Option<u32>,
    last_fallback_frame_id: Option<u32>,
    consecutive_holds: u32,
}

impl<const N: usize> Presenter<N> {
    pub fn new(config: PacingConfig) -> Self {
        Self {
            pool: BufferPool::new(config.max_in_flight),
            config,
            counters: PresentCounters::new(),
            mode: Mode::Native,
            last_new_frame_us: 0,
            last_native_frame_id: None,
            last_fallback_frame_id: None,
            consecutive_holds: 0,
        }
    }

    #[inline]
    pub fn config(&self) -> &PacingConfig {
        &self.config
    }

    #[inline]
    pub fn pool(&self) -> &BufferPool<N> {
        &self.pool
    }

    #[inline]
    pub fn counters(&self) -> &PresentCounters {
        &self.counters
    }

    #[inline]
    pub fn mode(&self) -> Mode {
        self.mode
    }

    #[inline]
    pub fn last_new_frame_us(&self) -> u64 {
        self.last_new_frame_us
    }

    /// Changes operating mode (disable, suspend, HOME overlay, or re-enable).
    /// Leaving `Mode::Native` clears any presented reference safely while
    /// preserving GPU fence protection on in-flight slots.
    pub fn set_mode(&mut self, mode: Mode, done_fence: u32) {
        if self.mode != mode {
            self.mode = mode;
            if mode != Mode::Native {
                self.pool.reset_preserving_fences(done_fence);
                self.last_native_frame_id = None;
                self.last_fallback_frame_id = None;
                self.consecutive_holds = 0;
            }
            self.counters
                .note_in_flight(self.pool.in_flight_count(done_fence));
        }
    }

    /// Full session reset (e.g., XMB return / game switch / savestate load).
    pub fn reset(&mut self, done_fence: u32) {
        self.pool.reset_preserving_fences(done_fence);
        self.last_new_frame_us = 0;
        self.last_native_frame_id = None;
        self.last_fallback_frame_id = None;
        self.consecutive_holds = 0;
        self.counters
            .note_in_flight(self.pool.in_flight_count(done_fence));
    }

    /// Record time spent waiting for a GPU fence.
    #[inline]
    pub fn record_gpu_wait(&mut self, wait_us: u64) {
        self.counters.record_gpu_wait(wait_us);
    }

    /// Record that a superseded frame was dropped before submission.
    #[inline]
    pub fn record_dropped(&mut self) {
        self.counters.record_drop();
    }

    /// Checks whether a candidate `frame_id` is strictly newer than the last
    /// presented native frame. Rejects duplicates and out-of-order late frames.
    fn classify_incoming_id(&mut self, frame_id: u32) -> bool {
        if let Some(last) = self.last_native_frame_id {
            let delta = frame_id.wrapping_sub(last) as i32;
            if delta == 0 {
                self.counters.record_duplicate();
                return false;
            }
            if delta < 0 {
                self.counters.record_drop();
                return false;
            }
        }
        true
    }

    /// Returns whether the display should wait up to `frame_wait_us` before polling.
    #[inline]
    pub fn wait_budget_us(&self, now_us: u64) -> u32 {
        if self.mode != Mode::Native {
            return 0;
        }
        wait_budget_us(now_us, self.last_new_frame_us, &self.config)
    }

    /// Reserves a slot to submit a native frame, returning `Acquire::WaitFence`
    /// when the bounded in-flight GPU limit is reached.
    pub fn begin_submit(&mut self, frame_id: u32, done_fence: u32) -> Option<Acquire> {
        if self.mode != Mode::Native {
            return None;
        }
        if !self.classify_incoming_id(frame_id) {
            return None;
        }
        let acq = self.pool.acquire_for_render(frame_id, done_fence);
        self.counters
            .note_in_flight(self.pool.in_flight_count(done_fence));
        Some(acq)
    }

    /// Marks an acquired slot as submitted to the GPU with `fence`.
    pub fn finish_submit(
        &mut self,
        slot: usize,
        frame_id: u32,
        fence: u32,
        captured_us: u64,
        done_fence: u32,
    ) -> bool {
        let ok = self
            .pool
            .mark_submitted(slot, frame_id, fence, captured_us, done_fence);
        self.counters
            .note_in_flight(self.pool.in_flight_count(done_fence));
        ok
    }

    /// Aborts a rendering slot after a submission error, switching to fallback.
    pub fn abort_submit(&mut self, slot: usize, done_fence: u32) {
        self.pool.cancel_render(slot);
        self.pool.clear_presented(done_fence);
        self.consecutive_holds = 0;
        self.counters
            .note_in_flight(self.pool.in_flight_count(done_fence));
    }

    /// Advances the presenter for one display pass / VSync tick.
    ///
    /// Guarantees:
    /// - Only a strictly newer completed native frame returns `PresentNew`.
    /// - Intermediate refreshes of 20/30 FPS games return `Repeat`, never `PresentNew`.
    /// - Late GPU completion holds the previous native frame only up to `max_held_refreshes`,
    ///   then falls back honestly to Sony's framebuffer.
    pub fn present_tick(
        &mut self,
        now_us: u64,
        done_fence: u32,
        input: FrameInput,
    ) -> PacingDecision {
        self.pool.poll_fences(done_fence);
        self.counters
            .note_in_flight(self.pool.in_flight_count(done_fence));

        if self.mode != Mode::Native {
            self.counters.record_fallback();
            return PacingDecision {
                action: PresentAction::Fallback,
                wait_fence: None,
            };
        }

        // Explicit CPU-drawn / fallback frame always selects Sony's picture.
        if let FrameInput::Fallback { frame_id } = input {
            self.last_fallback_frame_id = Some(frame_id);
            self.last_new_frame_us = now_us;
            self.consecutive_holds = 0;
            self.pool.clear_presented(done_fence);
            self.counters.record_fallback();
            return PacingDecision {
                action: PresentAction::Fallback,
                wait_fence: None,
            };
        }

        // Pick newest GPU-completed Ready frame (dropping any superseded older ones).
        let (ready, dropped_ready) = self.pool.take_newest_ready(done_fence);
        for _ in 0..dropped_ready {
            self.counters.record_drop();
        }

        if let Some((slot, frame_id, captured_us)) = ready {
            let is_strictly_new = match self.last_native_frame_id {
                None => true,
                Some(last) => frame_id.wrapping_sub(last) as i32 > 0,
            };
            if is_strictly_new {
                if self.pool.mark_presented(slot, done_fence) {
                    self.last_native_frame_id = Some(frame_id);
                    self.last_new_frame_us = now_us;
                    self.consecutive_holds = 0;
                    let latency = now_us.saturating_sub(captured_us);
                    self.counters.record_native(frame_id, latency);
                    return PacingDecision {
                        action: PresentAction::PresentNew { slot, frame_id },
                        wait_fence: self.pool.fence_for_budget(done_fence),
                    };
                }
            } else {
                // Duplicate or stale completed slot: retire without counting as native.
                self.pool.retire_slot(slot, done_fence);
                if frame_id == self.last_native_frame_id.unwrap_or(frame_id) {
                    self.counters.record_duplicate();
                } else {
                    self.counters.record_drop();
                }
            }
        }

        // If a native frame is still in flight or no new frame arrived, check if
        // we have a previously presented native frame we can repeat honestly.
        let in_flight = self.pool.in_flight_count(done_fence);
        if let Some(slot) = self.pool.presented_slot() {
            if let SlotState::Presented { frame_id, .. } = self.pool.slot(slot) {
                let waiting_on_late_gpu =
                    in_flight > 0 || matches!(input, FrameInput::Native { .. });
                if waiting_on_late_gpu {
                    self.consecutive_holds = self.consecutive_holds.saturating_add(1);
                    if self.consecutive_holds > self.config.max_held_refreshes {
                        // Held picture is too stale while GPU/capture fell behind:
                        // fall back honestly instead of freezing indefinitely.
                        self.pool.clear_presented(done_fence);
                        self.consecutive_holds = 0;
                        self.counters.record_fallback();
                        return PacingDecision {
                            action: PresentAction::Fallback,
                            wait_fence: self.pool.oldest_pending_fence(done_fence),
                        };
                    }
                } else {
                    // Normal 20/30 FPS cadence between game frames: repeat without penalty.
                    self.consecutive_holds = 0;
                }
                self.counters.record_repeat();
                return PacingDecision {
                    action: PresentAction::Repeat { slot, frame_id },
                    wait_fence: self.pool.fence_for_budget(done_fence),
                };
            }
        }

        // Nothing native ready or presented yet.
        self.counters.record_fallback();
        PacingDecision {
            action: PresentAction::Fallback,
            wait_fence: self.pool.oldest_pending_fence(done_fence),
        }
    }
}
