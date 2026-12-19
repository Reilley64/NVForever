# Failed HTPC performance experiments (2026-12-16)

Kept as historical evidence only. These branches came from the "NVForever on the HTPC"
session's streaming/frame-time work on the Linux HTPC. The session did not merge them and the
owner ruled them failures (2026-12-18): **do not merge, rebase or cherry-pick them into `main`.**
They live on the fork under `failed/` so the measurements behind them can be revisited.

| Fork branch | Tip | Change tried |
| --- | --- | --- |
| `failed/perf/approach-terrain` | 3630e40f2 | Pre-upload one folded terrain quadrant per idle update near a boundary |
| `failed/perf/cell-record-handoff` | 91d6a4b3b | Reuse cell read-ahead placements and base objects during sliced spawning |
| `failed/perf/pace-model-admission` | bd0f004c2 | Spread speculative model insertion across exterior gameplay frames |
| `failed/perf/separate-outer-reads` | 373dcf140 | Separate speculative read bursts from unfinished cell spawns |
| `failed/perf/entry-hotpaths` | 9314ef9f3 | Move pipeline writer launch off the frame thread and stream cache trailers |

Each branch sits on the pre-v0.10.0 line of the fork, so its other commits are older copies of
work that is already in `main`; only the tip commit is the experiment.
