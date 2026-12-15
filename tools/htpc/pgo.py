#!/usr/bin/env python3
"""Cargo RUSTC_WRAPPER for project-only PGO. Never used for ordinary builds."""

import os
from pathlib import Path
import sys


def is_project(root, package):
    return package.is_relative_to(root / "crates") or (
        package.parent == root / "engine" and package.name.startswith("nvf"))


def command(args, env):
    root = Path(env["NVF_PGO_ROOT"])
    package = Path(env.get("CARGO_MANIFEST_DIR", ""))
    # Explicit --target keeps host tools (build scripts, proc macros) out.
    if not is_project(root, package) or not any(a == "--target" or a.startswith("--target=") for a in args):
        return args
    flag = env["NVF_PGO_FLAG"]
    if env.get("CARGO_BIN_NAME") == "nvforever":
        if flag.startswith("-Cprofile-generate="):
            entry = root / "engine/nvforever/src/bin/nvforever.rs"
            index, = [i for i, arg in enumerate(args)
                      if arg.endswith("nvforever.rs") and Path(arg).resolve() == entry]
            args[index] = str(root / "tools/htpc/train.rs")
        Path(env["NVF_PGO_MARKER"]).touch()
    return [*args, flag]


if __name__ == "__main__":
    cmd = command(sys.argv[1:], os.environ)
    os.execvp(cmd[0], cmd)
