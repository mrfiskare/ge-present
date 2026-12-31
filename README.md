<p align="center"><img src="docs/assets/banner.svg" alt="ge-present banner: overlapping frames above evenly spaced vsync ticks" width="760"></p>

# ge-present

Low-latency, nonblocking delivery of native frames: buffer lifecycle, GPU synchronization, VSync pacing and safe fallback, as a thin patch for the NativeRes fork.

**Status: paused since 29 December 2026. Implemented, host-tested (`#![no_std]`) and integrated into the ge-gxm build.**
The policy crate (`ge-present`) provides zero-dependency bounded buffer lifecycle tracking,
wrap-safe GPU fence checks, VSync pacing, bounded hold/fallback classification, and honest
presentation counters. Its code is synced into `adrenaline-native-res/core/src/ge_present.rs`
for detached milestone builds alongside direct GPU-surface presentation in `vita/src/targets.rs`
and async fencing in `ge-gxm`.

## Purpose

A natively drawn frame is only useful if it reaches the screen on time, in order, without
stalling the PSP side or piling up latency. Upstream NativeRes already hands frames over with a
lock-free triple buffer (newest frame wins) and draws inside Adrenaline's own display loop. ge-present
measures waits, cadence, drops and latency first, then delivers only the necessary fixes: a bounded
frame lifecycle, correct fences, pacing for 20/30/60 FPS games, and honest counting of native versus
fallback frames.

## Scope and non-goals

- **In scope:** the frame handoff and buffer lifecycle (free → rendering/in flight → ready →
  presented/retired), GPU fences, VSync pacing, fallback to the original image, counters for ge-bench,
  deterministic host tests with simulated clocks.
- **Non-goals:** a new display driver, firmware changes, skipping GE state-changing work, counting
  duplicate presentations as native frames, or optimizing a path that is not a measured bottleneck.

## Ecosystem position

The ecosystem draws PSP games at the Vita's native 960×544 with GXM, alongside Sony's untouched PSP GE
(dual rendering), in an optimized fork of [NativeRes](https://github.com/Divi-0/adrenaline-native-res).

| Repository | Role | Status |
|---|---|---|
| [ge-gxm](https://github.com/mrfiskare/ge-gxm) | PSP GE → Vita GXM translation core | Paused since 29 December 2026: accurate, but too slow in heavy games |
| [ge-bench](https://github.com/mrfiskare/ge-bench) | Baselines, profiling and regression measurements | In use, on a real Vita with real games too |
| [adrenaline-native-res](https://github.com/mrfiskare/adrenaline-native-res) | Integration fork of NativeRes; holds the current renderer, KZODG | Feature work paused for a review, 31 December 2026 |
| [ge-capture](https://github.com/mrfiskare/ge-capture) | Low-overhead, faithful live GE capture and transport | Implemented in the fork for ge-gxm; documentation only; paused |
| [ge-cache](https://github.com/mrfiskare/ge-cache) | Graphics resource reuse and invalidation | First work merged into ge-gxm; documentation only; paused |
| [ge-fast](https://github.com/mrfiskare/ge-fast) | Measured performance patches for ge-gxm | Patches taken into ge-gxm; paused |
| **ge-present** (this repository) | Nonblocking frame delivery and pacing | Implemented for the ge-gxm build; paused |
| [ge-vita-companion](https://github.com/mrfiskare/ge-vita-companion) | Optional access to a physical Vita for hardware checks | In use |

Current direction: since 29 December 2026 the renderer under development is KZODG, in
[adrenaline-native-res](https://github.com/mrfiskare/adrenaline-native-res/tree/main/kzodg). It doesn't use ge-gxm, so the
repositories that served the ge-gxm build are paused, not abandoned.

## Build and test

`ge-present` is a zero-dependency `#![no_std]` Rust crate with deterministic host tests
(simulated clocks, wrap-around fences, ordering, bounded latency, repeats vs native frames,
and safe fallback):

```sh
cargo +nightly-2026-10-01 fmt --all -- --check
cargo +nightly-2026-10-01 clippy --workspace --all-targets -- -D warnings
cargo +nightly-2026-10-01 test --workspace
```

### Public API

- `lifecycle`: `BufferPool<N>`, `SlotState` (`Free` -> `Rendering` -> `InFlight` -> `Ready` ->
  `Presented` -> `Retired` -> `Free`), `Acquire`, `fence_done`, `DEFAULT_SLOTS = 3`.
- `pacing`: `Presenter<N>`, `PacingConfig`, `Mode`, `FrameInput`, `PresentAction`,
  `PacingDecision`, `wait_budget_us`, `PSP_LCD_PERIOD_US`, `FRAME_DUE_US`, `FRAME_WAIT_US`,
  `MAX_HELD_REFRESHES`.
- `counters`: `PresentCounters` (separate tracking for `presented_native`, `repeated`, `dropped`,
  `duplicates`, `fallback`, GPU waits, queue latency, and peak in-flight depth).

All 12 host tests in `tests/presenter.rs` pass with zero warnings. Physical-Vita integration
measurements are recorded in `adrenaline-native-res/docs/ge-milestones.md` (M2).

## Acceptance criteria

- Queue, lifetime and pacing logic is verified.
- Measured workloads show no avoidable presentation stalls, and latency is bounded.
- The original-frame fallback is preserved.
- No misleading native FPS claims.
- If upstream already performs well, only measured, necessary fixes and tests are delivered.

The full implementation brief, including the shared engineering rules, is in
[initial-one-shot.md](initial-one-shot.md). The verified upstream sources are listed in
[docs/references.md](docs/references.md).

## License and attribution

GPL-3.0-or-later; see [LICENSE](LICENSE). No third-party code is included at the scaffold stage. Code
later adapted from NativeRes (GPL-3.0-or-later) or PPSSPP (GPL-2.0-or-later) will keep its notices and
record its source revision. Game data, firmware and third-party frame dumps are never committed. This is
an independent community project, not affiliated with Sony or with the upstream projects it builds on.

## Contributing

Issues and pull requests are welcome. Keep changes small and measured. Include the commands you ran and
their real output, report host, Vita3K and hardware results separately, and never commit game content or
private dumps.

## AI disclosure

AI assistance is used for project planning, documentation and development. AI-generated changes are subject to testing and review; no claim of hardware validation is made without measured evidence. Contributions and issue reports are welcome.
