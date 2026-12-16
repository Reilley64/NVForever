# Local Linux release comparison

Run from the source root in the HTPC's normal **x86_64 GNU/Linux build distrobox**
(Python 3.11+, Rust and the usual [engine dependencies](../../.github/scripts/linux-libs.sh)).
Choose a **new** private path on an executable filesystem, outside the checkout,
installation and game data, mounted at the same absolute path on the host. Do
not share native binaries between machines. No command launches or installs anything.

```sh
work="$HOME/.cache/nvf-experiment-01"
# Optional: one job per physical core on the 7945HX. Unset for Cargo's default.
export CARGO_BUILD_JOBS=16
htpc() { python3 -B tools/htpc/build.py --work "$work" "$@"; }
htpc portable
htpc native
```

Each build prints JSON with `executable`, wall seconds and size. Compare portable
and native first; neither needs LLVM tools. Stock Cargo builds are unaffected.
Keep the same source, distrobox, compiler, Cargo config and system libraries
for all stages.

`native`, `generate` and `use` keep `-Ctarget-cpu=native` and pass
`--cfg=curve25519_dalek_backend="simd"` via `CARGO_ENCODED_RUSTFLAGS`.
[observed] With the locked curve25519-dalek 5.1.0 and no `precomputed-tables`,
its AVX-512 IFMA path imports a missing `BASEPOINT_ODD_LOOKUP_TABLE` (E0432).
The SIMD override selects dalek's supported fallback without disabling AVX-512
for other code. `portable` gets neither flag.

## Optional project-only PGO

Use the active rustc's `llvm-tools-preview` component **inside the build
environment**, or set `NVF_LLVM_PROFDATA` to the absolute path of a verified
`llvm-profdata` extracted from that same Rust distribution. Keep it set for
all PGO stages. The script prepends `$(rustc --print sysroot)/lib` to
`LD_LIBRARY_PATH` only for those tool calls and checks the LLVM version and
Rust release suffix when present. It never installs or searches system LLVM.

```sh
htpc generate
htpc train
# Run external training now; wait for every process to finish successfully.
htpc merge
htpc use
```

`train` prints a JSON handoff, **not a shell script**. Give the idle-gated
runner its `executable` and merge `env` (`LLVM_PROFILE_FILE` including the
literal `%m` and `%p`, `NVF_REPORTS=0`) into the game process environment.
Supply a disposable `NVFOREVER_HOME` and your own `--data` path. Serialize
external runs with `flock -n "$work/.nvf-htpc.lock"` around the foreground
runner, **after** obtaining the handoff. Start straight into gameplay
(`--play --load /path/to/training.nvfsave`) and quit to desktop. Avoid reloads
or returning to the menu: [process handoff](../../engine/nvforever/src/handoff.rs)
bypasses the old process's training write and can outlive the runner. Check
each run produced a non-empty profile. Discard the experiment on failed
training. Never mix unrelated profiles into `generate/raw/`.

Use mixed gameplay, not tests. Hold back another save, traversal and dialogue
for matched portable/native/`use` comparisons. Never benchmark `generate`.
Provide the same runtime files for each candidate: e.g. Linux FSR 4 looks for
`amd_fidelityfx_upscaler_vk.so` **beside the actual executable**
([ffx_api.rs](../../engine/nvforever/src/ffx_api.rs)); verify provider, HDR and
settings in logs. Builds check `ldd` in the distrobox; repeat it on the host
for each executable and any dynamically loaded provider, checking for missing
libraries and symbol versions. Reject simulation, visual or stability regressions
regardless of timings. Keep the installed portable build as the fallback.

## Boundaries

- `--release --locked`, incremental off, line tables retained. No job or memory
  limit imposed by the scripts. `--min-free-gib` defaults to 32 **before each
  build**; this is a disk preflight, not a quota. Monitor available space.
- Each build lets Cargo create a fresh temporary target and build directory
  under `--work`. Dependencies recompile each time because Cargo doesn't
  fingerprint the PGO flags added by the wrapper. On success or failure the
  script discards the temporary tree without running `cargo clean`. It never
  uses or modifies an old `native-target`. Start a new work path when
  switching from the old script; don't add or edit `CACHEDIR.TAG` files.
- [Rust PGO](https://doc.rust-lang.org/rustc/profile-guided-optimization.html)
  flags apply via a temporary `RUSTC_WRAPPER` only to target builds under
  `crates/` and `engine/nvf*`, not dependencies from the registry, vendored
  libraries or host tools. `generate` alone substitutes `train.rs` for the
  tiny desktop bin: it writes LLVM counters on success before the same
  [`exit_now`](../../engine/nvforever/src/crash.rs) calls `_exit`, bypassing
  `atexit`. `use` builds the original bin.
- Each stage publishes once. See `<work>/<stage>/build.json` for hashes,
  flags and build metadata. Changed source, CPU features, toolchain, generated
  executable, merged data or post-merge raw files invalidate the PGO chain.
  Start with a fresh work path; discard old work only when no process uses it.
  No game data or profiles belong in the repository.

Tooling tests (synthetic commands, no builds): `python3 -B -m unittest discover -s tools/htpc/tests -v`.

## Linux runtime checks

**Defaults.** Linux prefers 48 kHz stereo with a 2048-frame period, then tries
the same device's default. Check `audio output: opened` for the stream format.
Linux also syncs the save directory after replacement. A directory sync warning
on stderr means the slot was replaced but durability is uncertain. FaceGen
selects AVX2 when supported on x86-64 and batches half-float packing automatically.

**Experiments.** Set one variable per launch, before Vulkan starts. Prefix the
command only, for example `NVF_PRESENT_TIMING=1 ./nvforever`. Omit it and
restart for the baseline. Repeat the same save and route with the same cache
state, HDR, FSR and Gamescope settings. Check the run log, not just the flags.

- **Mesa Anti-Lag:** `NVF_MESA_ANTI_LAG=1 ./nvforever.sh` requests the layer
  only if both `ENABLE_LAYER_MESA_ANTI_LAG` and `DISABLE_LAYER_MESA_ANTI_LAG`
  are unset. Only the [release script](../release/nvforever.sh) translates this
  switch. Prefix the binary or GUI launcher with `ENABLE_LAYER_MESA_ANTI_LAG=1`
  instead. Look for `AMD Anti-Lag (VK_AMD_anti_lag) available`. The request
  leaves **Graphics > Latency reduction** unchanged. With frame generation off,
  turn that setting on and verify `latency reduction: on (AMD Anti-Lag)`.
  This also disables deferred present. Restore the setting after the test.
- `NVF_PRESENT_TIMING=1`: check `present timing on` and nonzero sample counts
  in `first_pixel_out interval_ns` under Gamescope. `present timing off` means
  no further samples on that path. This measures presentation, not TV latency.
- `NVF_HOST_IMAGE_COPY=1`: look for `RADV: first direct BC upload succeeded`.
  Unsupported or failed direct copies fall back to staging.
- `NVF_AUDIO_BUFFER_FRAMES=1024` or `512`: requests a shorter period, retrying
  2048 on failure. Check underruns and listen for crackle during loads.
- `NVF_AUDIO_SURROUND=1`: only for real HDMI 5.1 speakers. Verify
  `PipeWire HDMI spatial PCM` and move past a mono effect to check rear channels.
  LFE stays silent. Without a verified live map (`pw-dump`, `timeout`), expect stereo.
- `NVF_ARCHIVE_TIMING=1`: compare `archive timing: play` with `loading`.
  Worker read and decode times can overlap.
- `NVF_STREAM_PACE=adaptive`: budgets streaming from recent non-streaming
  update time and queue age. Check `stream pace summary: adaptive` on exit
  and watch for late models or actors. Unset keeps the shared policy.
- `NVF_READ_L3=1`: with CPU cache placement on auto, check `read pool L3:`
  for worker affinity changes. Only read workers on a verified x86-64 pair
  of 32 MiB L3 caches with suitable CPU masks qualify.
- `NVF_MEMORY_PSI=log`: inspect `Linux memory PSI some` and `keep unused`.
  `NVF_MEMORY_PSI=1` also shortens idle cache retention in steps when
  sustained memory stalls coincide with low available RAM.

## Session profiles on Linux

Use a separate optimized build of the same engine revision as your installed
release. From `engine/`, set a separate `CARGO_TARGET_DIR` and run
`cargo build --release --locked -p nvforever --features nvforever/tracy`.
Keep the regular executable. In a private `profiling/` directory next to it, put:

- The new `nvforever`, this directory's `session_profile.py`, and a text file
  named `revision` with the build's Git SHA.
- `tracy-capture` and `tracy-csvexport` from Tracy 0.14.1, matching the
  client in the engine lockfile. No allocation tracing is needed.
- Relative links to the release's schemas, lang and upscaler libraries.
  Hard-link the regular executable as `profiling/release` so replacing the
  regular executable by rename disables the old profiling build.

Set `NVF_SESSION_PROFILE=1` for `nvforever.sh` to use this build. Set it to
`0` for the regular build. No test settings or open network ports are needed.
The launcher filters noisy scheduler and query spans, retaining system names.
Confirm any performance fix on the regular build.

The collector saves private JSON every 15 seconds and at exit under
`$XDG_STATE_HOME/nvforever/profiles` (default `~/.local/state/nvforever/profiles`).
From the installation directory, read the newest summary first. Only export a
saved trace if needed, after closing the game:

```sh
python3 -ISB profiling/session_profile.py
python3 -ISB profiling/session_profile.py --zones /path/to/capture.tracy
```

Each report covers one engine process. Frame times exclude non-gameplay,
gaps of two seconds or more and the first second after a break. A hitch
is at least 24 ms and 1.45 times the recent median. The eight worst rows
give milliseconds, elapsed seconds, frame number, cell and Tracy connection
flag. `during_tracy` is a subset of `gameplay`. `missed` counts gaps in
frame numbers. The game drops samples instead of waiting for disk I/O.

Six-second localhost samples start after a few seconds of play, then every
five gameplay minutes or after a hitch, with a 90-second cooldown. A follow-up
cannot recover the triggering frame. Low free RAM or disk space skips a sample.
Keep up to 24 summaries and eight captures (256 MiB total after rotation);
older report entries can refer to expired captures. Raw traces may contain
paths and log messages. Keep them private. CPU self times across threads
overlap, and GPU passes can nest. Don't add them to estimate frame time.
