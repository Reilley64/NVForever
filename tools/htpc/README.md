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
The only codegen change in `native` is `-Ctarget-cpu=native`. Keep the same
source, distrobox, compiler, Cargo config and system libraries for all stages.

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
- Portable builds use a temporary target. The native stages share one private
  `<work>/native-target` for external dependencies. Wrapper-injected flags
  aren't part of Cargo's fingerprint, so the script uses package-scoped
  `cargo clean` there before reuse and rejects cached project code. The cache
  persists even on failure; delete it when finished, with no active builds.
  Timings for warm stages include only the work actually done.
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
