<p align="center"><img src="docs/assets/banner.svg" alt="ge-present banner: overlapping frames above evenly spaced vsync ticks" width="760"></p>

# ge-present

Low-latency, nonblocking delivery of native frames: buffer lifecycle, GPU synchronization, VSync pacing and safe fallback, as a thin patch for the NativeRes fork.

**Status: Planned · scaffold only.** This repository currently holds documentation and an implementation
prompt. No code, tests, CI or releases exist yet.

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
| [ge-gxm](https://github.com/mrfiskare/ge-gxm) | PSP GE → Vita GXM translation core | In development |
| [ge-bench](https://github.com/mrfiskare/ge-bench) | Baselines, profiling and regression measurements | Software verified; hardware deferred |
| [adrenaline-native-res](https://github.com/mrfiskare/adrenaline-native-res) | Integration fork of NativeRes; the final product | Fork · integration planned |
| [ge-capture](https://github.com/mrfiskare/ge-capture) | Low-overhead, faithful live GE capture and transport | Planned · scaffold only |
| [ge-cache](https://github.com/mrfiskare/ge-cache) | Graphics resource reuse and invalidation | Planned · scaffold only |
| [ge-fast](https://github.com/mrfiskare/ge-fast) | Measured performance patches for ge-gxm | Planned · scaffold only |
| **ge-present** (this repository) | Nonblocking frame delivery and pacing | Planned · scaffold only |
| [ge-vita-companion](https://github.com/mrfiskare/ge-vita-companion) | Optional access to a physical Vita for hardware checks | In development |

Development order: ge-gxm completion → ge-bench → adrenaline-native-res integration → ge-capture → ge-cache → ge-fast → ge-present → final integration and hardware validation in the fork. Benchmark evidence may reorder the optimization projects. No project's core tests may depend on a later project existing.

## Build and test

Nothing is implemented yet. The implementation session will add a host-testable Rust policy module
with `cargo test` tests (simulated clocks and queues, no fake GPU) and a fork patch with documented target
build steps. Until then there is nothing to build.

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
