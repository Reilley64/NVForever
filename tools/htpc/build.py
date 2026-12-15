"""Local Linux NVForever release comparison. Never installs or runs the game."""

import argparse
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import time
import tomllib

import pgo

ROOT = Path(__file__).resolve().parents[2]
HOST = "x86_64-unknown-linux-gnu"
GIB = 1 << 30
BUILD = ["cargo", "build", "--release", "--locked", "-p", "nvforever", "--bin", "nvforever",
         "--target", HOST, "--message-format=json-render-diagnostics"]


def run(*args, env=None, stderr=None):
    return subprocess.run(args, check=True, cwd=ROOT / "engine", env=env,
                          stdout=subprocess.PIPE, stderr=stderr, text=True).stdout.strip()


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def sources():
    # Also works on a source export and includes uncommitted changes and local crates.
    files = [ROOT / name for name in ("Cargo.toml", "Cargo.lock", "tools/htpc/build.py",
                                      "tools/htpc/pgo.py", "tools/htpc/train.rs")]
    for tree in (".cargo", "engine", "crates", "vendor", "schemas", "lang", "templates"):
        for base, dirs, names in os.walk(ROOT / tree):
            dirs[:] = [d for d in dirs if d not in (".git", "target") and not d.startswith("target-")]
            files.extend(Path(base) / name for name in names)
    h = hashlib.sha256()
    for path in sorted(files):
        h.update(os.fsencode(path.relative_to(ROOT)) + b"\0" + digest(path).encode())
    return h.hexdigest()


def inputs():
    rustc = run("rustc", "-vV")
    if f"host: {HOST}" not in rustc.splitlines():
        raise ValueError(f"expected a native {HOST} toolchain")
    return {"source": sources(), "rustc": rustc, "cargo": run("cargo", "-V"),
            "cpu": next(line.strip() for line in run("rustc", "--print", "target-cpus").splitlines()
                        if line.lstrip().startswith("native")),
            "cfg": run("rustc", "-Ctarget-cpu=native", "--print", "cfg")}


def profdata(rustc):
    lib = Path(run("rustc", "--print", "sysroot")) / "lib"
    tool = Path(os.environ.get("NVF_LLVM_PROFDATA", lib / "rustlib" / HOST / "bin/llvm-profdata"))
    if not tool.is_absolute():
        raise ValueError("NVF_LLVM_PROFDATA must be an absolute path")
    if not tool.is_file():
        raise ValueError(f"missing {tool}; need llvm-tools-preview for this rustc")

    # An extracted Rust tool may not have libLLVM at its usual relative path.
    # Do not leak this search path to the build or the game.
    def invoke(*args):
        paths = [str(lib), os.environ.get("LD_LIBRARY_PATH")]
        return run(tool, *args, env=dict(os.environ, LD_LIBRARY_PATH=os.pathsep.join(filter(None, paths))))

    version = r"(\d+\.\d+\.\d+)"
    expected = re.search(r"LLVM version: " + version, rustc)
    actual = re.search(r"LLVM version " + version + r"(?:-rust-" + version + r"[-\w.]*)?(?=\s|$)",
                       invoke("--version"))
    if (not expected or not actual or actual[1] != expected[1]
            or (actual[2] and f"release: {actual[2]}" not in rustc.splitlines())):
        raise ValueError(f"LLVM version mismatch between rustc and {tool}")
    return invoke


@contextmanager
def locked(work):
    import fcntl

    if work.is_relative_to(ROOT) or any(c == "%" or ord(c) < 32 for c in str(work)):
        raise ValueError("choose a private work path outside the checkout without % or control characters")
    lock = work / ".nvf-htpc.lock"
    if not work.exists():
        work.mkdir(mode=0o700, parents=True)
        lock.touch(exist_ok=False)
    if not lock.is_file() or lock.is_symlink():
        raise ValueError("refusing an existing non-HTPC directory; choose a new --work path")
    with lock.open("rb") as f:
        try:
            fcntl.flock(f, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            raise ValueError(f"busy: {work}") from None
        yield


def require_space(work, needed):
    free = shutil.disk_usage(work).free
    if free < needed:
        raise ValueError(f"only {free / GIB:.1f} GiB free; need {needed / GIB:.1f} GiB before this step")


def prepare_native(target, identity, env):
    # Cargo doesn't fingerprint flags added *inside* RUSTC_WRAPPER. Explicitly
    # invalidate our packages, never the shared Bevy/wgpu dependency graph.
    stamp = target / "htpc-inputs.json"
    if target.is_symlink():
        raise ValueError("refusing a linked native target")
    if not target.exists():
        target.mkdir()
        stamp.write_text(json.dumps(identity))
        return
    if not stamp.is_file() or json.loads(stamp.read_text()) != identity:
        raise ValueError("stale native target; start a fresh --work")
    packages = tomllib.loads((ROOT / "engine/Cargo.lock").read_text(encoding="utf-8"))["package"]
    names = [p["name"] for p in packages if "source" not in p and p["name"].startswith(("fnv-", "nvf-", "nvforever"))]
    if "nvforever" not in names:
        raise ValueError("missing nvforever in engine/Cargo.lock")
    run("cargo", "clean", "--release", "--locked", "--target", HOST, "--target-dir", target,
        *(arg for name in names for arg in ("-p", name)), env=env)


def compile_game(stage, work, scratch, out, identity):
    flags = ["-Cstrip=none"]
    if stage != "portable":
        # Dalek 5.1.0's AVX-512 backend imports a table absent without precomputed-tables.
        flags.extend(["-Ctarget-cpu=native", '--cfg=curve25519_dalek_backend="simd"'])
    env = os.environ.copy()
    for key in list(env):
        if key.startswith(("CARGO_PROFILE_RELEASE_", "NVF_")) or key in (
            "RUSTFLAGS", "RUSTC", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER", "LLVM_PROFILE_FILE",
            "CARGO_BUILD_RUSTFLAGS", "CARGO_BUILD_RUSTC", "CARGO_TARGET_DIR", "CARGO_BUILD_TARGET_DIR",
        ):
            del env[key]
    target = scratch / "target" if stage == "portable" else work / "native-target"
    env.update(CARGO_ENCODED_RUSTFLAGS="\x1f".join(flags), CARGO_BUILD_BUILD_DIR=str(target),
               CARGO_PROFILE_RELEASE_DEBUG="line-tables-only", CARGO_PROFILE_RELEASE_STRIP="none",
               RUSTC="rustc", RUSTC_WRAPPER="", RUSTC_WORKSPACE_WRAPPER="",
               CARGO_INCREMENTAL="0", TMPDIR=str(scratch))
    if stage != "portable":
        prepare_native(target, identity, env)
    if stage in ("generate", "use"):
        # Don't pay to instrument Bevy, wgpu or the rest of the external graph.
        if stage == "generate":
            # Only train's explicit LLVM_PROFILE_FILE can contribute to the merge.
            profile = f"-Cprofile-generate={work / 'unassigned'}"
            (out / "raw").mkdir()
        else:
            profile = f"-Cprofile-use={work / 'merge/game.profdata'}"
        wrapper = scratch / "pgo.py"
        wrapper.write_text((ROOT / "tools/htpc/pgo.py").read_text())
        wrapper.chmod(0o700)
        marker = scratch / "instrumented"
        env.update(RUSTC_WRAPPER=str(wrapper), NVF_PGO_FLAG=profile,
                   NVF_PGO_ROOT=str(ROOT), NVF_PGO_MARKER=str(marker))
    messages = run(*BUILD, "--target-dir", target, env=env)
    if stage in ("generate", "use") and not marker.is_file():
        raise ValueError("PGO wrapper did not see the nvforever target")
    binaries = []
    for line in messages.splitlines():
        if not line.startswith("{"):
            continue
        msg = json.loads(line)
        if msg.get("reason") != "compiler-artifact":
            continue
        if (msg["fresh"] and "custom-build" not in msg["target"]["kind"]
                and pgo.is_project(ROOT, Path(msg["manifest_path"]).parent)):
            raise ValueError(f"unexpected cached project artifact: {msg['manifest_path']}")
        if msg["target"]["name"] == "nvforever" and "bin" in msg["target"]["kind"] and msg["executable"]:
            binaries.append(Path(msg["executable"]).resolve())
    if len(binaries) != 1 or not binaries[0].is_relative_to(target):
        raise ValueError("expected one nvforever executable inside the private Cargo target")
    exe = out / "nvforever"
    binaries[0].replace(exe)
    deps = run("ldd", exe, env=dict(os.environ, LC_ALL="C"), stderr=subprocess.STDOUT)
    if "not found" in deps:
        raise ValueError(f"missing Linux launch dependencies:\n{deps}")
    return {"flags": flags, "project_pgo": env.get("NVF_PGO_FLAG"),
            "bytes": exe.stat().st_size, "sha256": digest(exe)}


def raw_profiles(work, prefix):
    folder = work / "generate/raw"
    files = sorted(folder.iterdir())
    if not files or any(not p.match(prefix + "*.profraw") or p.is_symlink() or not p.is_file()
                        or not p.stat().st_size for p in files):
        raise ValueError("expected non-empty nvf-*.profraw files from completed training runs")
    return {p.name: digest(p) for p in files}


def merge(work, tool, out, prefix):
    raw = raw_profiles(work, prefix)
    folder = work / "generate/raw"
    require_space(work, 2 * GIB + sum((folder / name).stat().st_size for name in raw))
    profile = out / "game.profdata"
    tool("merge", "--failure-mode=any", "-o", profile,
        *(folder / name for name in raw))
    summary = tool("show", profile)
    if not re.search(r"Maximum function count: [1-9]", summary) or raw != raw_profiles(work, prefix):
        raise ValueError("profile is empty or training changed during merge")
    return {"raw": raw, "sha256": digest(profile), "summary": summary}


def verify(work, stage, name, identity):
    folder = work / stage
    record = json.loads((folder / "build.json").read_text())
    if record["inputs"] != identity or record["sha256"] != digest(folder / name):
        raise ValueError(f"stale {stage} inputs or modified artifact; start a fresh --work")
    return record


def execute(stage, work, min_free_gib):
    dest = work / stage
    if dest.exists() or dest.is_symlink():
        raise ValueError(f"will not overwrite {dest}; start a fresh --work")
    identity = inputs()
    if stage not in ("portable", "native"):
        tool = profdata(identity["rustc"])
    if stage in ("train", "merge", "use"):
        generated = verify(work, "generate", "nvforever", identity)
        prefix = "nvf-" + generated["sha256"][:16] + "-"
    if stage == "train":
        if (work / "merge").exists():
            raise ValueError("training closed after merge")
        require_space(work, 2 * GIB)
        return {"executable": str(work / "generate/nvforever"),
                "env": {"LLVM_PROFILE_FILE": str(work / "generate/raw" / (prefix + "%m-%p.profraw")),
                        "NVF_REPORTS": "0"}}
    if stage == "use":
        merged = verify(work, "merge", "game.profdata", identity)
        if merged["raw"] != raw_profiles(work, prefix):
            raise ValueError("training changed after merge; start a fresh --work")
    if stage != "merge":
        require_space(work, min_free_gib * GIB)
    start = time.monotonic()
    with tempfile.TemporaryDirectory(dir=work) as tmp:
        scratch = Path(tmp)
        out = scratch / "result"
        out.mkdir()
        if stage == "merge":
            record = merge(work, tool, out, prefix)
        else:
            record = compile_game(stage, work, scratch, out, identity)
        if inputs() != identity:
            raise ValueError("source or toolchain changed during the operation")
        record.update(inputs=identity, seconds=round(time.monotonic() - start, 2))
        (out / "build.json").write_text(json.dumps(record, indent=2) + "\n")
        out.rename(dest)
    if stage == "merge":
        return {"profile": str(dest / "game.profdata"), "summary": record["summary"]}
    return {"executable": str(dest / "nvforever"), "seconds": record["seconds"], "bytes": record["bytes"]}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stage", choices=("portable", "native", "generate", "train", "merge", "use"))
    parser.add_argument("--work", type=Path, required=True, help="dedicated new path outside the checkout")
    parser.add_argument("--min-free-gib", type=int, default=32, help="preflight before each Cargo build (default 32)")
    args = parser.parse_args()
    if sys.platform != "linux" or args.min_free_gib < 1:
        parser.error("requires Linux and a positive --min-free-gib")
    work = args.work.resolve()
    try:
        with locked(work):
            print(json.dumps(execute(args.stage, work, args.min_free_gib)))
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        parser.exit(1, f"htpc: {error}\n")


if __name__ == "__main__":
    main()
