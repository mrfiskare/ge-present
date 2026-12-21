// SPDX-License-Identifier: GPL-3.0-or-later
//! Deterministic simulated-clock host tests for `ge-present`.

use ge_present::{
    fence_done, Acquire, BufferPool, FrameInput, Mode, PacingConfig, PresentAction, Presenter,
    SlotState, PSP_LCD_PERIOD_US,
};

fn submit_and_tick(
    p: &mut Presenter,
    now_us: u64,
    frame_id: u32,
    fence: u32,
    done_fence: u32,
    gpu_done_on_tick: u32,
) -> PresentAction {
    let acq = p.begin_submit(frame_id, done_fence).expect("acquire");
    let slot = match acq {
        Acquire::Slot(s) => s,
        Acquire::WaitFence(f) => panic!("unexpected wait on fence {f}"),
    };
    assert!(p.finish_submit(slot, frame_id, fence, now_us, done_fence));
    p.present_tick(
        now_us,
        gpu_done_on_tick,
        FrameInput::Native {
            frame_id,
            captured_us: now_us,
        },
    )
    .action
}

#[test]
fn pacing_60fps_against_60hz() {
    let mut p = Presenter::new(PacingConfig::default());
    for i in 1u32..=60 {
        let t = i as u64 * PSP_LCD_PERIOD_US;
        let action = submit_and_tick(&mut p, t, i, i, i - 1, i);
        assert!(matches!(action, PresentAction::PresentNew { frame_id, .. } if frame_id == i));
    }
    let c = p.counters();
    assert_eq!(c.presented_native, 60);
    assert_eq!(c.repeated, 0);
    assert_eq!(c.fallback, 0);
    assert_eq!(c.dropped, 0);
    assert_eq!(c.last_presented_frame_id, Some(60));
}

#[test]
fn pacing_30fps_against_60hz_repeats_honestly() {
    let mut p = Presenter::new(PacingConfig::default());
    let mut fence = 0u32;
    for vsync in 0u32..60 {
        let t = (vsync + 1) as u64 * PSP_LCD_PERIOD_US;
        if vsync % 2 == 0 {
            fence += 1;
            let action = submit_and_tick(&mut p, t, fence, fence, fence - 1, fence);
            assert!(
                matches!(action, PresentAction::PresentNew { frame_id, .. } if frame_id == fence)
            );
        } else {
            let decision = p.present_tick(t, fence, FrameInput::Unavailable);
            assert!(
                matches!(decision.action, PresentAction::Repeat { frame_id, .. } if frame_id == fence)
            );
        }
    }
    let c = p.counters();
    assert_eq!(c.presented_native, 30);
    assert_eq!(c.repeated, 30);
    assert_eq!(c.fallback, 0);
    assert_eq!(c.dropped, 0);
}

#[test]
fn pacing_20fps_against_60hz_repeats_honestly() {
    let mut p = Presenter::new(PacingConfig::default());
    let mut fence = 0u32;
    for vsync in 0u32..60 {
        let t = (vsync + 1) as u64 * PSP_LCD_PERIOD_US;
        if vsync % 3 == 0 {
            fence += 1;
            let action = submit_and_tick(&mut p, t, fence, fence, fence - 1, fence);
            assert!(
                matches!(action, PresentAction::PresentNew { frame_id, .. } if frame_id == fence)
            );
        } else {
            let decision = p.present_tick(t, fence, FrameInput::Unavailable);
            assert!(
                matches!(decision.action, PresentAction::Repeat { frame_id, .. } if frame_id == fence)
            );
        }
    }
    let c = p.counters();
    assert_eq!(c.presented_native, 20);
    assert_eq!(c.repeated, 40);
    assert_eq!(c.fallback, 0);
}

#[test]
fn queue_full_and_newest_frame_wins_drops_stale() {
    let cfg = PacingConfig {
        max_in_flight: 3,
        ..PacingConfig::default()
    };
    let mut p: Presenter = Presenter::new(cfg);

    // Submit 3 frames before GPU finishes any of them.
    for i in 1u32..=3 {
        let acq = p.begin_submit(i, 0).unwrap();
        let slot = match acq {
            Acquire::Slot(s) => s,
            Acquire::WaitFence(f) => panic!("expected free slot for frame {i}, got wait {f}"),
        };
        assert!(p.finish_submit(slot, i, i, i as u64 * 1000, 0));
    }

    // Pool is now full (max_in_flight = 3); must wait on fence 1 (oldest pending).
    assert_eq!(p.begin_submit(4, 0), Some(Acquire::WaitFence(1)));

    // All 3 complete simultaneously -> newest (3) wins, 1 and 2 are dropped honestly.
    let decision = p.present_tick(16_683, 3, FrameInput::Unavailable);
    assert!(matches!(
        decision.action,
        PresentAction::PresentNew { frame_id: 3, .. }
    ));
    assert_eq!(p.counters().presented_native, 1);
    assert_eq!(p.counters().dropped, 2);
}

#[test]
fn late_gpu_completion_holds_bounded_then_falls_back() {
    let cfg = PacingConfig {
        max_held_refreshes: 2,
        max_in_flight: 2,
        ..PacingConfig::default()
    };
    let mut p: Presenter = Presenter::new(cfg);

    // Frame 1 completes and is presented.
    let a1 = submit_and_tick(&mut p, 16_683, 1, 1, 0, 1);
    assert!(matches!(a1, PresentAction::PresentNew { frame_id: 1, .. }));

    // Frame 2 is submitted but GPU stalls (done_fence stays at 1).
    let slot2 = match p.begin_submit(2, 1).unwrap() {
        Acquire::Slot(s) => s,
        Acquire::WaitFence(f) => panic!("unexpected wait {f}"),
    };
    assert!(p.finish_submit(slot2, 2, 2, 20_000, 1));

    // Refresh 1 & 2: allowed to hold frame 1.
    let d1 = p.present_tick(33_366, 1, FrameInput::Unavailable);
    assert!(matches!(
        d1.action,
        PresentAction::Repeat { frame_id: 1, .. }
    ));
    let d2 = p.present_tick(50_049, 1, FrameInput::Unavailable);
    assert!(matches!(
        d2.action,
        PresentAction::Repeat { frame_id: 1, .. }
    ));

    // Refresh 3: exceeds max_held_refreshes -> honest Fallback.
    let d3 = p.present_tick(66_732, 1, FrameInput::Unavailable);
    assert_eq!(d3.action, PresentAction::Fallback);
    assert_eq!(d3.wait_fence, Some(2));

    // Frame 2 finally finishes -> presented natively!
    let d4 = p.present_tick(83_415, 2, FrameInput::Unavailable);
    assert!(matches!(
        d4.action,
        PresentAction::PresentNew { frame_id: 2, .. }
    ));
    assert_eq!(p.counters().presented_native, 2);
    assert_eq!(p.counters().repeated, 2);
    assert_eq!(p.counters().fallback, 1);
}

#[test]
fn duplicate_and_late_frame_ids_are_rejected() {
    let mut p = Presenter::new(PacingConfig::default());
    assert!(matches!(
        submit_and_tick(&mut p, 16_683, 10, 1, 0, 1),
        PresentAction::PresentNew { frame_id: 10, .. }
    ));

    // Duplicate ID 10 rejected.
    assert_eq!(p.begin_submit(10, 1), None);
    assert_eq!(p.counters().duplicates, 1);

    // Late/older ID 9 rejected and counted as dropped.
    assert_eq!(p.begin_submit(9, 1), None);
    assert_eq!(p.counters().dropped, 1);

    // Forward ID 11 accepted and presented.
    assert!(matches!(
        submit_and_tick(&mut p, 33_366, 11, 2, 1, 2),
        PresentAction::PresentNew { frame_id: 11, .. }
    ));
    assert_eq!(p.counters().presented_native, 2);
}

#[test]
fn fence_order_and_u32_wraparound() {
    assert!(fence_done(0, u32::MAX));
    assert!(fence_done(5, u32::MAX - 2));
    assert!(!fence_done(u32::MAX - 1, u32::MAX));
    assert!(!fence_done(u32::MAX, 1));

    let mut pool: BufferPool<3> = BufferPool::new(2);
    let s0 = match pool.acquire_for_render(u32::MAX - 1, u32::MAX - 2) {
        Acquire::Slot(s) => s,
        other => panic!("expected slot, got {other:?}"),
    };
    assert!(pool.mark_submitted(s0, u32::MAX - 1, u32::MAX - 1, 10, u32::MAX - 2));
    let s1 = match pool.acquire_for_render(u32::MAX, u32::MAX - 2) {
        Acquire::Slot(s) => s,
        other => panic!("expected slot, got {other:?}"),
    };
    assert!(pool.mark_submitted(s1, u32::MAX, u32::MAX, 20, u32::MAX - 2));

    // Budget (2) hit across wrap boundary -> wait on oldest (u32::MAX - 1).
    assert_eq!(
        pool.acquire_for_render(0, u32::MAX - 2),
        Acquire::WaitFence(u32::MAX - 1)
    );
    // Completing u32::MAX - 1 frees slot s0 while s1 remains InFlight.
    pool.poll_fences(u32::MAX - 1);
    assert!(matches!(pool.slot(s0), SlotState::Ready { .. }));
    assert!(matches!(pool.slot(s1), SlotState::InFlight { .. }));

    // Completing 0 (wrapped past u32::MAX) completes s1 too.
    pool.poll_fences(0);
    assert!(matches!(pool.slot(s1), SlotState::Ready { .. }));
}

#[test]
fn reset_suspend_and_mode_change_preserve_in_flight_fences() {
    let mut p = Presenter::new(PacingConfig::default());

    // Frame 1 is presented and retired after frame 2 starts.
    assert!(matches!(
        submit_and_tick(&mut p, 16_683, 1, 1, 0, 1),
        PresentAction::PresentNew { frame_id: 1, .. }
    ));

    // Submit frame 2 with fence 2 NOT yet done.
    let s2 = match p.begin_submit(2, 1).unwrap() {
        Acquire::Slot(s) => s,
        other => panic!("unexpected {other:?}"),
    };
    assert!(p.finish_submit(s2, 2, 2, 20_000, 1));

    // Disable renderer / suspend while fence 2 is still running.
    p.set_mode(Mode::Disabled, 1);
    assert!(matches!(p.pool().slot(s2), SlotState::Retired { fence: 2 }));
    assert_eq!(
        p.present_tick(33_366, 1, FrameInput::Unavailable).action,
        PresentAction::Fallback
    );

    // Re-enable before fence 2 finishes: slot s2 MUST remain protected!
    p.set_mode(Mode::Native, 1);
    assert!(matches!(p.pool().slot(s2), SlotState::Retired { fence: 2 }));
    assert_eq!(p.pool().in_flight_count(1), 1);

    // Once fence 2 finishes, slot s2 becomes Free again.
    let mut pool_check = BufferPool::<3>::new(2);
    let idx = match pool_check.acquire_for_render(1, 0) {
        Acquire::Slot(i) => i,
        other => panic!("{other:?}"),
    };
    pool_check.mark_submitted(idx, 1, 10, 0, 0);
    pool_check.reset_preserving_fences(9);
    assert!(matches!(
        pool_check.slot(idx),
        SlotState::Retired { fence: 10 }
    ));
    pool_check.poll_fences(10);
    assert!(matches!(pool_check.slot(idx), SlotState::Free));

    // System overlay and XMB reset transitions return Fallback cleanly.
    p.set_mode(Mode::SystemOverlay, 2);
    assert_eq!(
        p.present_tick(
            50_049,
            2,
            FrameInput::Native {
                frame_id: 3,
                captured_us: 49_000
            }
        )
        .action,
        PresentAction::Fallback
    );
    p.set_mode(Mode::Native, 2);
    p.reset(2);
    assert!(matches!(
        submit_and_tick(&mut p, 66_732, 100, 3, 2, 3),
        PresentAction::PresentNew { frame_id: 100, .. }
    ));
}

#[test]
fn fallback_mode_switches_cleanly_to_native_and_back() {
    let mut p = Presenter::new(PacingConfig::default());
    assert!(matches!(
        submit_and_tick(&mut p, 16_683, 1, 1, 0, 1),
        PresentAction::PresentNew { frame_id: 1, .. }
    ));
    let fb = p.present_tick(33_366, 1, FrameInput::Fallback { frame_id: 2 });
    assert_eq!(fb.action, PresentAction::Fallback);
    assert_eq!(p.pool().presented_slot(), None);
    // Subsequent unavailable tick stays fallback until a new native frame completes.
    assert_eq!(
        p.present_tick(50_049, 1, FrameInput::Unavailable).action,
        PresentAction::Fallback
    );
    // New native frame 3 resumes cleanly.
    assert!(matches!(
        submit_and_tick(&mut p, 66_732, 3, 2, 1, 2),
        PresentAction::PresentNew { frame_id: 3, .. }
    ));
    assert_eq!(p.counters().presented_native, 2);
    assert_eq!(p.counters().fallback, 2);
}

#[test]
fn resource_lifetime_never_overwrites_presented_or_in_flight_slot() {
    let mut pool: BufferPool<3> = BufferPool::new(2);
    let s0 = match pool.acquire_for_render(1, 0) {
        Acquire::Slot(s) => s,
        other => panic!("{other:?}"),
    };
    pool.mark_submitted(s0, 1, 1, 0, 0);
    pool.poll_fences(1);
    assert!(pool.mark_presented(s0, 1));

    // Slot s0 is Presented -> next acquire must pick a different slot.
    let s1 = match pool.acquire_for_render(2, 1) {
        Acquire::Slot(s) => s,
        other => panic!("{other:?}"),
    };
    assert_ne!(s1, s0);
    pool.mark_submitted(s1, 2, 2, 10, 1);

    // s1 is InFlight (fence 2 not done), s0 is Presented -> next acquire must pick s2.
    let s2 = match pool.acquire_for_render(3, 1) {
        Acquire::Slot(s) => s,
        other => panic!("{other:?}"),
    };
    assert_ne!(s2, s0);
    assert_ne!(s2, s1);
    pool.mark_submitted(s2, 3, 3, 20, 1);

    // Now max_in_flight (2) reached -> MUST wait on fence 2, never overwrite s0/s1/s2.
    assert_eq!(pool.acquire_for_render(4, 1), Acquire::WaitFence(2));
}

#[test]
fn wait_budget_matches_due_window() {
    let cfg = PacingConfig::default();
    let mut p: Presenter = Presenter::new(cfg);
    assert!(matches!(
        submit_and_tick(&mut p, 100_000, 1, 1, 0, 1),
        PresentAction::PresentNew { frame_id: 1, .. }
    ));
    assert_eq!(p.wait_budget_us(105_000), 0);
    assert_eq!(p.wait_budget_us(112_001), cfg.frame_wait_us);
    p.set_mode(Mode::Disabled, 1);
    assert_eq!(p.wait_budget_us(200_000), 0);
}

#[test]
fn bounded_latency_under_sustained_overload() {
    let cfg = PacingConfig {
        max_in_flight: 2,
        max_held_refreshes: 2,
        ..PacingConfig::default()
    };
    let mut p: Presenter = Presenter::new(cfg);
    let mut done_fence = 0u32;
    let mut fence = 0u32;
    let mut frame_id = 0u32;

    for tick in 1u64..=200 {
        let now_us = tick * 8_000; // capture producing faster than GPU
                                   // GPU finishes one frame every 2 ticks.
        if tick % 2 == 0 && done_fence < fence {
            done_fence += 1;
        }
        frame_id += 1;
        match p.begin_submit(frame_id, done_fence) {
            Some(Acquire::Slot(slot)) => {
                fence += 1;
                assert!(p.finish_submit(slot, frame_id, fence, now_us, done_fence));
            }
            Some(Acquire::WaitFence(_)) => {
                p.record_gpu_wait(1_000);
                p.record_dropped();
            }
            None => {}
        }
        let _ = p.present_tick(now_us, done_fence, FrameInput::Unavailable);
        assert!(
            p.pool().in_flight_count(done_fence) <= cfg.max_in_flight,
            "in-flight depth exceeded bound"
        );
    }
    assert!(p.counters().in_flight_depth_max <= cfg.max_in_flight);
    assert!(p.counters().presented_native > 0);
    assert!(p.counters().gpu_wait_count > 0);
}
