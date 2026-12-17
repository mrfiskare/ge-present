# References for ge-present

Public sources inspected while this repository was set up. Revisions are the ones read at setup time; re-verify before reuse, since upstreams move. A listed license is what the source states or what GitHub detects. Check the actual files before copying anything.

| Source | Revision inspected | License | Use here |
|---|---|---|---|
| [NativeRes (upstream)](https://github.com/Divi-0/adrenaline-native-res) | `8140645230b629130330e36bafb4a6d48edeffd0` (main, 2026-12-15) | GPL-3.0-or-later | Integration base. Rust workspace: `core` (host-testable GE handling), `vita`, `plugin`, `psp`, `replay`, `shadercompiler`. Direct reuse with notices. |
| [ge-gxm](https://github.com/mrfiskare/ge-gxm) | `62443ec06a73c0e6d67d3a7d15465ebe3667b053` (master, 2026-12-17, pre-completion snapshot) | GPL-3.0-or-later | Translation core under active development; re-discover its finished interface before use. |
| [PPSSPP](https://github.com/hrydgard/ppsspp) | `de655576d26d54aa77f820d5640f9a13cd5d3197` (master, 2026-12-16) | GPL-2.0-or-later (per-file headers) | GE semantics and algorithms. Adapt narrowly with attribution; combinable with GPL-3.0-or-later. |
| [Adrenaline (isage)](https://github.com/isage/Adrenaline) | `17f59342cee50341f0aac610eadac379edc591aa` (master) | GPL-3.0 (GitHub detection) | Host environment: `user/menu.c` display loop, `user/main.c`, `cef/` PSP side, lifecycle. |
| [vitaGL](https://github.com/Rinnegatamante/vitaGL) | `bc2d8142a60e3c80beb2c04b837174c39505cfeb` (master, 2026-12-13) | LGPL-3.0 | GXM techniques (`source/gxm.c`, `source/utils/gpu_utils.c`, `source/textures.c`). Not a rendering dependency. |
| [VitaSDK samples](https://github.com/vitasdk/samples) | `974d32bd751190b59100d8967ac7dabf825599e7` (master, 2026-12-13) | CC0-1.0 | Build conventions. Little GXM content; use VitaSDK's `psp2/gxm.h` headers for API facts. |
| [uOFW](https://github.com/uofw/uofw) | `f7b0623168842f02cddbdbf9437ac0c2380c51c8` (master, 2026-11-07) | Permissive (see COPYING) | `include/ge_user.h`, `include/ge_kernel.h`, `include/display.h`: firmware interfaces. |

## Reuse rules

- GPL-3.0-or-later and GPL-2.0-or-later code may be adapted into this GPL-3.0-or-later project. Keep the original copyright notices and SPDX identifiers, and record the source revision and your modifications next to adapted code.
- Sources with missing, placeholder or unclear licenses are behaviour references only: read them, and write clean implementations from documented behaviour.
- Never commit game images, firmware, keys, saves, raw device dumps or third-party frame dumps. Use small synthetic fixtures; point at local corpora with `GE_CORPUS_DIR` / `NATIVERES_TESTS`.
