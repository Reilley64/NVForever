"""Synthetic toolchain; no Cargo, game, git checkout or LLVM installation needed."""

import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

HERE = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(HERE))
import build
import pgo

NATIVE_FLAGS = ["-Cstrip=none", "-Ctarget-cpu=native", '--cfg=curve25519_dalek_backend="simd"']


class Pipeline(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve() / "source"
        self.work = self.root.parent / "private build"
        self.work.mkdir()
        (self.root / "engine").mkdir(parents=True)
        (self.root / "tools/htpc").mkdir(parents=True)
        for name in ("Cargo.toml", "Cargo.lock", "engine/Cargo.lock"):
            (self.root / name).write_text("initial")
        for name in ("build.py", "pgo.py", "train.rs"):
            shutil.copyfile(HERE / name, self.root / "tools/htpc" / name)
        self.llvm = self.root.parent / "lib/rustlib" / build.HOST / "bin/llvm-profdata"
        self.llvm.parent.mkdir(parents=True)
        self.llvm.touch()
        self.version = "23.1.5-rust-1.100.1-stable"
        self.ldd = "libc.so.6 => /lib/libc.so.6"
        self.cached_package = "engine/vendor/bevy_render"
        self.enterContext(mock.patch.dict(os.environ))
        os.environ.pop("NVF_LLVM_PROFDATA", None)
        self.summary = "Maximum function count: 42"
        self.envs = []
        self.enterContext(mock.patch.object(build, "ROOT", self.root))
        self.enterContext(mock.patch.object(build, "run", self.fake_run))
        self.disk = self.enterContext(mock.patch.object(build.shutil, "disk_usage"))
        self.disk.return_value.free = 120 * build.GIB

    def fake_run(self, *args, env=None, stderr=None):
        if args == ("rustc", "-vV"):
            return f"host: {build.HOST}\nrelease: 1.100.1\nLLVM version: 23.1.5"
        if args == ("rustc", "--print", "sysroot"):
            return str(self.root.parent)
        if args == ("rustc", "--print", "target-cpus"):
            return "Available CPUs:\n    native - current CPU (test)"
        if args == ("rustc", "-Ctarget-cpu=native", "--print", "cfg"):
            return 'target_feature="fma"'
        if args == ("cargo", "-V"):
            return "cargo test-version"
        if args[:2] == ("cargo", "build"):
            self.assertNotIn("--jobs", args)
            self.assertNotIn("-j", args)
            self.assertIn("--release", args)
            self.assertIn("--locked", args)
            self.assertEqual(args[args.index("--target") + 1], build.HOST)
            target = args[args.index("--target-dir") + 1]
            self.assertTrue(target.is_relative_to(self.work))
            self.assertEqual(str(target), env["CARGO_BUILD_BUILD_DIR"])
            self.assertEqual(target.parent, Path(env["TMPDIR"]))
            self.assertFalse(target.exists(), "Cargo must create its own target")
            target.mkdir()
            self.envs.append(env)
            if env["RUSTC_WRAPPER"]:
                self.assertTrue(Path(env["RUSTC_WRAPPER"]).is_file())
                self.wrapper(env)
            exe = target / "from cargo, not a guessed path"
            exe.write_bytes(b"sample")
            cached = {"reason": "compiler-artifact", "fresh": True, "target": {"kind": ["lib"], "name": "lib"},
                      "manifest_path": str(self.root / self.cached_package / "Cargo.toml")}
            binary = {"reason": "compiler-artifact", "fresh": False, "executable": str(exe),
                      "target": {"name": "nvforever", "kind": ["bin"]}}
            return json.dumps(cached) + "\n" + json.dumps(binary)
        if args[0] == "ldd":
            self.assertEqual(env["LC_ALL"], "C")
            self.assertTrue(args[1].is_file())
            return self.ldd
        if args[0] == self.llvm:
            self.assertEqual(env["LD_LIBRARY_PATH"].split(os.pathsep)[0], str(self.root.parent / "lib"))
        if args == (self.llvm, "--version"):
            return f"LLVM (http://llvm.org/):\n  LLVM version {self.version}\n  Optimized build."
        if args[:2] == (self.llvm, "merge"):
            self.assertIn("--failure-mode=any", args)
            self.assertFalse(any(str(arg).startswith("--num-threads") for arg in args))
            args[args.index("-o") + 1].write_bytes(b"merged")
            return ""
        if args[:2] == (self.llvm, "show"):
            return self.summary
        self.fail(args)

    def wrapper(self, env):
        package = self.root / "engine/nvforever"
        entry = package / "src/bin/nvforever.rs"
        args = ["rustc", "--target", build.HOST, str(package / "src/main.rs")]
        flag = env["NVF_PGO_FLAG"]
        for path in ("crates/fnv-game", "engine/nvf-play", "engine/nvforever"):
            lib = dict(env, CARGO_MANIFEST_DIR=str(self.root / path))
            self.assertEqual(pgo.command(args.copy(), lib), args + [flag])
            self.assertEqual(pgo.command(["rustc", "build.rs"], lib), ["rustc", "build.rs"])
        for path in ("engine/vendor/bevy_render", "vendor/rapier3d", "registry"):
            vendor = dict(env, CARGO_MANIFEST_DIR=str(self.root / path))
            self.assertEqual(pgo.command(args.copy(), vendor), args)
        self.assertFalse(Path(env["NVF_PGO_MARKER"]).exists())
        args[-1] = str(entry)
        binary = dict(env, CARGO_MANIFEST_DIR=str(package), CARGO_BIN_NAME="nvforever")
        command = pgo.command(args.copy(), binary)
        if flag.startswith("-Cprofile-generate="):
            entry = self.root / "tools/htpc/train.rs"
        self.assertEqual(command, [*args[:-1], str(entry), flag])

    def step(self, stage):
        return build.execute(stage, self.work, 32)

    def train(self):
        result = self.step("generate")
        config = self.step("train")
        self.assertEqual(config["executable"], result["executable"])
        self.assertEqual(config["env"]["NVF_REPORTS"], "0")
        raw = Path(config["env"]["LLVM_PROFILE_FILE"].replace("%m", "123_0").replace("%p", "42"))
        raw.write_bytes(b"training")
        return raw

    def test_portable_and_native_independent_of_llvm_and_ambient_flags(self):
        self.llvm.unlink()
        with mock.patch.dict(os.environ, RUSTFLAGS="-Cprofile-generate", NVF_OFFICIAL_BUILD="1",
                             CARGO_ENCODED_RUSTFLAGS="-Cstrip=symbols", CARGO_PROFILE_RELEASE_LTO="true"):
            self.step("portable")
            self.step("native")
        self.assertEqual(self.envs[0]["CARGO_ENCODED_RUSTFLAGS"], "-Cstrip=none")
        self.assertEqual(self.envs[1]["CARGO_ENCODED_RUSTFLAGS"].split("\x1f"), NATIVE_FLAGS)
        for env in self.envs:
            self.assertNotIn("NVF_OFFICIAL_BUILD", env)
            self.assertNotIn("RUSTFLAGS", env)
            self.assertNotIn("CARGO_PROFILE_RELEASE_LTO", env)
            self.assertEqual(env["CARGO_PROFILE_RELEASE_DEBUG"], "line-tables-only")
            self.assertFalse(env["RUSTC_WRAPPER"])
            self.assertFalse(Path(env["TMPDIR"]).exists())
        with self.assertRaisesRegex(ValueError, "llvm-tools"):
            self.step("generate")

    def test_builds_use_disposable_targets_and_respect_jobs(self):
        with mock.patch.dict(os.environ, CARGO_BUILD_JOBS="16", CARGO_TARGET_DIR="shared",
                             CARGO_BUILD_BUILD_DIR="shared", CARGO_BIN_NAME="nvforever",
                             CARGO_MANIFEST_DIR=str(self.root / "engine/nvforever"),
                             LLVM_PROFILE_FILE="ambient.profraw"):
            self.step("native")
            self.train()
            self.step("merge")
            self.step("use")
        self.assertEqual({p.name for p in self.work.iterdir()}, {"native", "generate", "merge", "use"})
        for stage, env in zip(("native", "generate", "use"), self.envs, strict=True):
            self.assertNotIn("CARGO_TARGET_DIR", env)
            self.assertNotIn("CARGO_BIN_NAME", env)
            self.assertNotIn("CARGO_MANIFEST_DIR", env)
            self.assertNotIn("LLVM_PROFILE_FILE", env)
            self.assertFalse(Path(env["TMPDIR"]).exists())
            self.assertEqual(env["CARGO_ENCODED_RUSTFLAGS"].split("\x1f"), NATIVE_FLAGS)
            record = json.loads((self.work / stage / "build.json").read_text())
            self.assertEqual(record["flags"], NATIVE_FLAGS)
            self.assertEqual(env["CARGO_BUILD_JOBS"], "16")
            self.assertTrue((self.work / stage / "nvforever").is_file())

    def test_retry_after_failure_discards_partial_project_build(self):
        self.ldd = "libexample.so.1 => not found"
        with self.assertRaisesRegex(ValueError, "libexample"):
            self.step("generate")
        self.assertEqual(list(self.work.iterdir()), [])
        self.ldd = "libexample.so.1 => /lib/libexample.so.1"
        self.step("generate")
        self.assertTrue((self.work / "generate/nvforever").is_file())

    def test_missing_binary_wrapper_invocation_blocks_publication(self):
        with mock.patch.object(self, "wrapper"), self.assertRaisesRegex(ValueError, "PGO wrapper"):
            self.step("generate")
        self.assertEqual(list(self.work.iterdir()), [])

    def test_reused_project_code_or_stale_native_build_cannot_be_published(self):
        self.step("native")
        self.cached_package = "crates/fnv-game"
        with self.assertRaisesRegex(ValueError, "cached project artifact"):
            self.step("generate")
        self.assertFalse((self.work / "generate").exists())
        (self.root / "Cargo.toml").write_text("changed")
        with self.assertRaisesRegex(ValueError, "stale native inputs"):
            self.step("generate")
        self.assertEqual(len(self.envs), 2)

    def test_isolated_tool_and_its_libraries_only_for_llvm_commands(self):
        self.llvm.unlink()
        self.llvm = self.root.parent / "isolated tools/llvm-profdata"
        self.llvm.parent.mkdir()
        self.llvm.touch()
        with mock.patch.dict(os.environ, NVF_LLVM_PROFDATA=str(self.llvm), LD_LIBRARY_PATH="previous"):
            self.train()
            self.step("merge")
            self.step("use")
        for env in self.envs:
            self.assertNotIn("NVF_LLVM_PROFDATA", env)
            self.assertEqual(env["LD_LIBRARY_PATH"], "previous")

    def test_invalid_tool_override_fails_before_build(self):
        with mock.patch.dict(os.environ, NVF_LLVM_PROFDATA="relative/llvm-profdata"):
            with self.assertRaisesRegex(ValueError, "absolute"):
                self.step("generate")
        with mock.patch.dict(os.environ, NVF_LLVM_PROFDATA=str(self.root / "missing")):
            with self.assertRaisesRegex(ValueError, "missing"):
                self.step("generate")
        for version in ("23.1.5-rust-1.100.0-stable", "23.1.50-rust-1.100.1-stable", "23.1.5.1"):
            self.version = version
            with self.subTest(version=version), self.assertRaisesRegex(ValueError, "mismatch"):
                self.step("generate")
        self.assertFalse(self.envs)

    def test_unresolved_linux_dependencies_prevent_publication(self):
        self.ldd = "libexample.so.1 => not found"
        with self.assertRaisesRegex(ValueError, "libexample"):
            self.step("portable")
        self.assertFalse((self.work / "portable").exists())

    def test_training_and_use(self):
        self.train()
        profile = self.step("merge")["profile"]
        with self.assertRaisesRegex(ValueError, "closed"):
            self.step("train")
        self.step("use")
        generate, use = self.envs
        self.assertEqual(generate["CARGO_ENCODED_RUSTFLAGS"], use["CARGO_ENCODED_RUSTFLAGS"])
        self.assertEqual(generate["NVF_PGO_FLAG"], f"-Cprofile-generate={self.work / 'unassigned'}")
        self.assertEqual(use["NVF_PGO_FLAG"], f"-Cprofile-use={profile}")
        with self.assertRaisesRegex(ValueError, "overwrite"):
            self.step("generate")

    def test_stale_inputs_never_reach_use_build(self):
        raw = self.train()
        merged = Path(self.step("merge")["profile"])
        for path in (raw, merged, self.root / "engine/Cargo.lock", self.work / "generate/nvforever"):
            with self.subTest(path=path):
                old = path.read_bytes()
                path.write_bytes(b"changed")
                with self.assertRaisesRegex(ValueError, "stale|changed"):
                    self.step("use")
                path.write_bytes(old)
        self.assertEqual(len(self.envs), 1)

    def test_llvm_and_space_checked_before_build(self):
        self.version = "20.1.1"
        with self.assertRaisesRegex(ValueError, "mismatch"):
            self.step("generate")
        self.disk.return_value.free = build.GIB
        with self.assertRaisesRegex(ValueError, "GiB"):
            self.step("native")
        self.assertFalse(self.envs)

    def test_missing_or_empty_counts_never_published(self):
        self.step("generate")
        with self.assertRaisesRegex(ValueError, "profraw"):
            self.step("merge")
        stale = self.work / "generate/raw/nvf-test.profraw"
        stale.write_bytes(b"another binary")
        with self.assertRaisesRegex(ValueError, "profraw"):
            self.step("merge")
        stale.unlink()
        pattern = self.step("train")["env"]["LLVM_PROFILE_FILE"]
        Path(pattern.replace("%m-%p", "123_0-42")).write_bytes(b"training")
        self.summary = "Maximum function count: 0"
        with self.assertRaisesRegex(ValueError, "empty"):
            self.step("merge")
        self.assertFalse((self.work / "merge").exists())

    def test_out_of_tree_artifact_never_moved(self):
        installed = self.root.parent / "installed"
        installed.write_bytes(b"untouched")
        message = json.dumps({"reason": "compiler-artifact", "executable": str(installed), "fresh": False,
                              "target": {"name": "nvforever", "kind": ["bin"]}})
        with mock.patch.object(build, "inputs", return_value={}), mock.patch.object(
                build, "run", return_value=message):
            with self.assertRaisesRegex(ValueError, "private Cargo target"):
                self.step("portable")
        self.assertEqual(installed.read_bytes(), b"untouched")
        self.assertEqual(list(self.work.iterdir()), [])

    def test_change_during_build_aborts_publication(self):
        with mock.patch.object(build, "inputs", side_effect=[{"source": "a"}, {"source": "b"}]):
            with self.assertRaisesRegex(ValueError, "changed during"):
                self.step("portable")
        self.assertEqual(list(self.work.iterdir()), [])

    def test_build_failure_discards_scratch_and_publishes_nothing(self):
        with mock.patch.object(build, "inputs", return_value={}), mock.patch.object(
                build, "run", side_effect=subprocess.CalledProcessError(1, "cargo")):
            with self.assertRaises(subprocess.CalledProcessError):
                self.step("portable")
        self.assertEqual(list(self.work.iterdir()), [])

    @unittest.skipUnless(sys.platform == "linux", "requires Linux flock")
    def test_lock_rejects_foreign_directory_and_concurrent_writer(self):
        with self.assertRaisesRegex(ValueError, "refusing"), build.locked(self.work):
            self.fail()
        self.work.rmdir()
        with build.locked(self.work):
            with self.assertRaisesRegex(ValueError, "busy"), build.locked(self.work):
                self.fail()
        with build.locked(self.work):
            pass
