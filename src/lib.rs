// SPDX-License-Identifier: GPL-3.0-or-later
//! Nonblocking frame delivery, bounded buffer lifecycle, GPU fencing and
//! VSync pacing policy for NativeRes + `ge-gxm`.
//!
//! Zero external dependencies and `#![no_std]` so the exact same module runs
//! both on the PS Vita plugin and in deterministic host tests.

#![no_std]

#[cfg(test)]
extern crate std;

pub mod counters;
pub mod lifecycle;
pub mod pacing;

pub use counters::PresentCounters;
pub use lifecycle::{fence_done, Acquire, BufferPool, SlotState, DEFAULT_SLOTS};
pub use pacing::{
    wait_budget_us, FrameInput, Mode, PacingConfig, PacingDecision, PresentAction, Presenter,
    FRAME_DUE_US, FRAME_WAIT_US, MAX_HELD_REFRESHES, PSP_LCD_PERIOD_US,
};
