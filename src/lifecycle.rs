// SPDX-License-Identifier: GPL-3.0-or-later
//! Bounded presentation-slot lifecycle with wrap-safe GPU fence tracking.
//!
//! Each slot progresses strictly through:
//! `Free -> Rendering -> InFlight -> Ready -> Presented -> Retired -> Free`.
//!
//! Invariants enforced:
//! - A slot currently `Presented` (scanning out) is never acquired for rendering.
//! - A slot with an unfinished GPU fence (`!fence_done(done, fence)`) is never
//!   reused or overwritten.
//! - Total simultaneous in-flight GPU submissions cannot exceed `max_in_flight`.

/// Default slot count (triple buffering allows 1 presented, 1 ready/in-flight,
/// 1 rendering without stalling).
pub const DEFAULT_SLOTS: usize = 3;

/// Wrap-around-safe sequence comparison matching `nativeres_core::frame_pool::segment_done`.
#[inline]
pub fn fence_done(done: u32, target: u32) -> bool {
    done.wrapping_sub(target) as i32 >= 0
}

/// Lifecycle state of one presentation slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotState {
    /// Available for immediate rendering.
    Free,
    /// Being recorded/submitted on the CPU/worker thread.
    Rendering { frame_id: u32 },
    /// Submitted to the GPU; awaiting completion of `fence`.
    InFlight {
        frame_id: u32,
        fence: u32,
        captured_us: u64,
    },
    /// GPU work for `fence` finished; ready for display selection.
    Ready {
        frame_id: u32,
        fence: u32,
        captured_us: u64,
    },
    /// Currently selected for scanout on the display.
    Presented { frame_id: u32, fence: u32 },
    /// Superseded or invalidated while `fence` may still be active on the GPU.
    Retired { fence: u32 },
}

impl SlotState {
    /// Returns the GPU fence protecting this slot, if any.
    #[inline]
    pub fn fence(self) -> Option<u32> {
        match self {
            SlotState::InFlight { fence, .. }
            | SlotState::Ready { fence, .. }
            | SlotState::Presented { fence, .. }
            | SlotState::Retired { fence } => Some(fence),
            SlotState::Free | SlotState::Rendering { .. } => None,
        }
    }

    #[inline]
    pub fn is_in_flight(self, done_fence: u32) -> bool {
        matches!(self.fence(), Some(f) if !fence_done(done_fence, f))
    }
}

/// Result of attempting to acquire a slot for rendering a new frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Acquire {
    /// Slot index ready to be filled (already transitioned to `SlotState::Rendering`).
    Slot(usize),
    /// Must wait for this GPU fence before a slot or in-flight budget frees up.
    WaitFence(u32),
}

/// Bounded pool of `N` presentation slots with explicit fence ownership.
pub struct BufferPool<const N: usize = DEFAULT_SLOTS> {
    slots: [SlotState; N],
    max_in_flight: usize,
    presented_slot: Option<usize>,
    last_fence: u32,
    have_fence: bool,
}

impl<const N: usize> BufferPool<N> {
    /// Creates a new pool with all `N` slots `Free` and bounded `max_in_flight` (>= 1, <= N).
    pub const fn new(max_in_flight: usize) -> Self {
        let clamped = if max_in_flight == 0 {
            1
        } else if max_in_flight > N {
            N
        } else {
            max_in_flight
        };
        Self {
            slots: [SlotState::Free; N],
            max_in_flight: clamped,
            presented_slot: None,
            last_fence: 0,
            have_fence: false,
        }
    }

    #[inline]
    pub fn slot(&self, index: usize) -> SlotState {
        self.slots[index]
    }

    #[inline]
    pub fn slots(&self) -> &[SlotState; N] {
        &self.slots
    }

    #[inline]
    pub fn max_in_flight(&self) -> usize {
        self.max_in_flight
    }

    #[inline]
    pub fn presented_slot(&self) -> Option<usize> {
        self.presented_slot
    }

    /// Returns the most recently submitted fence value, if any.
    #[inline]
    pub fn last_fence(&self) -> Option<u32> {
        self.have_fence.then_some(self.last_fence)
    }

    /// Number of slots whose GPU fence has not yet completed at `done_fence`.
    pub fn in_flight_count(&self, done_fence: u32) -> usize {
        self.slots
            .iter()
            .filter(|s| s.is_in_flight(done_fence))
            .count()
    }

    /// Advances all slots whose GPU fences are now complete at `done_fence`:
    /// - `InFlight` -> `Ready`
    /// - `Retired` -> `Free`
    pub fn poll_fences(&mut self, done_fence: u32) {
        for slot in &mut self.slots {
            match *slot {
                SlotState::InFlight {
                    frame_id,
                    fence,
                    captured_us,
                } if fence_done(done_fence, fence) => {
                    *slot = SlotState::Ready {
                        frame_id,
                        fence,
                        captured_us,
                    };
                }
                SlotState::Retired { fence } if fence_done(done_fence, fence) => {
                    *slot = SlotState::Free;
                }
                _ => {}
            }
        }
    }

    /// Returns the oldest unfinished fence across all slots (for bounded waiting).
    pub fn oldest_pending_fence(&self, done_fence: u32) -> Option<u32> {
        let mut oldest: Option<u32> = None;
        for slot in &self.slots {
            if let Some(fence) = slot.fence() {
                if !fence_done(done_fence, fence) {
                    oldest = Some(match oldest {
                        None => fence,
                        Some(cur) if fence.wrapping_sub(cur) as i32 > 0 => cur,
                        Some(_) => fence,
                    });
                }
            }
        }
        oldest
    }

    /// Returns the fence to wait on when `in_flight_count >= max_in_flight`,
    /// targeting the slot that will drop in-flight depth below `max_in_flight`.
    pub fn fence_for_budget(&self, done_fence: u32) -> Option<u32> {
        let in_flight = self.in_flight_count(done_fence);
        if in_flight < self.max_in_flight {
            return None;
        }
        self.oldest_pending_fence(done_fence)
    }

    /// Acquires a slot to begin rendering `frame_id`.
    ///
    /// Never returns a `Presented` slot, a `Rendering` slot, or any slot with
    /// an unfinished GPU fence. Returns `Acquire::WaitFence(f)` when the
    /// in-flight limit is reached or no free/retired/stale-ready slot exists.
    pub fn acquire_for_render(&mut self, frame_id: u32, done_fence: u32) -> Acquire {
        self.poll_fences(done_fence);

        // Enforce bounded in-flight GPU depth first.
        if let Some(wait) = self.fence_for_budget(done_fence) {
            return Acquire::WaitFence(wait);
        }

        // Prefer a completely Free slot.
        if let Some(idx) = self.slots.iter().position(|s| matches!(s, SlotState::Free)) {
            self.slots[idx] = SlotState::Rendering { frame_id };
            return Acquire::Slot(idx);
        }

        // Next prefer an already-completed Ready slot that is not the newest ready
        // (newest-wins will never lose the freshest unpresented frame).
        let mut ready_indices = [0usize; N];
        let mut ready_count = 0usize;
        for (i, s) in self.slots.iter().enumerate() {
            if matches!(s, SlotState::Ready { .. }) {
                ready_indices[ready_count] = i;
                ready_count += 1;
            }
        }
        if ready_count > 1 {
            // Pick the oldest ready slot by frame_id wrap-safe ordering.
            let mut oldest_idx = ready_indices[0];
            let mut oldest_id = match self.slots[oldest_idx] {
                SlotState::Ready { frame_id, .. } => frame_id,
                _ => unreachable!(),
            };
            for &idx in &ready_indices[1..ready_count] {
                if let SlotState::Ready { frame_id, .. } = self.slots[idx] {
                    if frame_id.wrapping_sub(oldest_id) as i32 > 0 {
                        continue;
                    }
                    oldest_idx = idx;
                    oldest_id = frame_id;
                }
            }
            self.slots[oldest_idx] = SlotState::Rendering { frame_id };
            return Acquire::Slot(oldest_idx);
        }

        // Otherwise, we can reuse the single Ready slot if needed (superseded
        // when caller explicitly decides to overwrite stale unpresented output)
        // only if no other slot is free — wait if it's still presented or in-flight.
        if ready_count == 1 {
            let idx = ready_indices[0];
            self.slots[idx] = SlotState::Rendering { frame_id };
            return Acquire::Slot(idx);
        }

        // Every non-presented slot is Rendering or still awaiting a GPU fence.
        match self.oldest_pending_fence(done_fence) {
            Some(fence) => Acquire::WaitFence(fence),
            None => {
                // Single-slot fallback if someone acquired while another slot is Presented.
                Acquire::WaitFence(self.last_fence)
            }
        }
    }

    /// Transitions a `Rendering` slot to `InFlight` with GPU `fence`.
    /// If the slot's fence is already signaled at `done_fence`, transitions
    /// directly to `Ready`.
    pub fn mark_submitted(
        &mut self,
        slot: usize,
        frame_id: u32,
        fence: u32,
        captured_us: u64,
        done_fence: u32,
    ) -> bool {
        if !matches!(self.slots[slot], SlotState::Rendering { frame_id: cur } if cur == frame_id) {
            return false;
        }
        self.last_fence = fence;
        self.have_fence = true;
        if fence_done(done_fence, fence) {
            self.slots[slot] = SlotState::Ready {
                frame_id,
                fence,
                captured_us,
            };
        } else {
            self.slots[slot] = SlotState::InFlight {
                frame_id,
                fence,
                captured_us,
            };
        }
        true
    }

    /// Aborts a `Rendering` slot (submission failed before GPU work was queued).
    pub fn cancel_render(&mut self, slot: usize) {
        if matches!(self.slots[slot], SlotState::Rendering { .. }) {
            self.slots[slot] = SlotState::Free;
        }
    }

    /// Selects the newest `Ready` slot (wrap-safe `frame_id`), retiring any
    /// older `Ready` slots and returning `(slot, frame_id, captured_us, dropped_count)`.
    pub fn take_newest_ready(&mut self, done_fence: u32) -> (Option<(usize, u32, u64)>, u64) {
        self.poll_fences(done_fence);
        let mut best: Option<(usize, u32, u64)> = None;
        let mut ready_count = 0u64;
        for (i, s) in self.slots.iter().enumerate() {
            if let SlotState::Ready {
                frame_id,
                captured_us,
                ..
            } = *s
            {
                ready_count += 1;
                best = match best {
                    None => Some((i, frame_id, captured_us)),
                    Some((_, best_id, _)) if frame_id.wrapping_sub(best_id) as i32 > 0 => {
                        Some((i, frame_id, captured_us))
                    }
                    Some(cur) => Some(cur),
                };
            }
        }
        let Some((best_idx, best_id, best_us)) = best else {
            return (None, 0);
        };
        let mut dropped = 0u64;
        for (i, s) in self.slots.iter_mut().enumerate() {
            if i != best_idx {
                if let SlotState::Ready { fence, .. } = *s {
                    *s = if fence_done(done_fence, fence) {
                        SlotState::Free
                    } else {
                        SlotState::Retired { fence }
                    };
                    dropped += 1;
                }
            }
        }
        let _ = ready_count;
        (Some((best_idx, best_id, best_us)), dropped)
    }

    /// Marks `slot` as `Presented`, retiring the previously `Presented` slot.
    ///
    /// Returns `false` if `slot` is not `Ready` (or `Presented`).
    pub fn mark_presented(&mut self, slot: usize, done_fence: u32) -> bool {
        let (frame_id, fence) = match self.slots[slot] {
            SlotState::Ready {
                frame_id, fence, ..
            } => (frame_id, fence),
            SlotState::Presented { .. } => return true,
            _ => return false,
        };
        if let Some(prev) = self.presented_slot {
            if prev != slot {
                if let SlotState::Presented { fence: pf, .. } = self.slots[prev] {
                    self.slots[prev] = if fence_done(done_fence, pf) {
                        SlotState::Free
                    } else {
                        SlotState::Retired { fence: pf }
                    };
                }
            }
        }
        self.slots[slot] = SlotState::Presented { frame_id, fence };
        self.presented_slot = Some(slot);
        true
    }

    /// Invalidates any `Presented` slot without freeing unfinished GPU memory.
    /// Used on fallback, renderer disable, suspend, or game quit.
    pub fn clear_presented(&mut self, done_fence: u32) {
        if let Some(prev) = self.presented_slot.take() {
            if let SlotState::Presented { fence, .. } = self.slots[prev] {
                self.slots[prev] = if fence_done(done_fence, fence) {
                    SlotState::Free
                } else {
                    SlotState::Retired { fence }
                };
            }
        }
    }

    /// Retires a specific `Ready` or `InFlight` slot (e.g., duplicate or stale frame ID),
    /// keeping GPU fence protection until `done_fence` passes its fence.
    pub fn retire_slot(&mut self, slot: usize, done_fence: u32) {
        match self.slots[slot] {
            SlotState::Ready { fence, .. } | SlotState::InFlight { fence, .. } => {
                self.slots[slot] = if fence_done(done_fence, fence) {
                    SlotState::Free
                } else {
                    SlotState::Retired { fence }
                };
            }
            SlotState::Rendering { .. } => self.slots[slot] = SlotState::Free,
            _ => {}
        }
    }

    /// Drops all `Ready`, `Presented`, and `Rendering` logical ownership while
    /// preserving `Retired { fence }` protection for any GPU work not yet finished.
    pub fn reset_preserving_fences(&mut self, done_fence: u32) {
        self.presented_slot = None;
        for slot in &mut self.slots {
            match *slot {
                SlotState::Free => {}
                SlotState::Rendering { .. } => *slot = SlotState::Free,
                SlotState::InFlight { fence, .. }
                | SlotState::Ready { fence, .. }
                | SlotState::Presented { fence, .. }
                | SlotState::Retired { fence } => {
                    *slot = if fence_done(done_fence, fence) {
                        SlotState::Free
                    } else {
                        SlotState::Retired { fence }
                    };
                }
            }
        }
    }
}
