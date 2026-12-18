#!/usr/bin/env python3
"""Build the offline-installable StreamController plugin archive."""

import argparse
import gzip
import json
import os
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile


ROOT = Path(__file__).resolve().parents[1]
PLUGIN = "com_thefitzzz_flighttelemetrydeck"
TARGET = "x86_64-unknown-linux-gnu"
ARCHIVE = "flight-telemetry-deck-streamcontroller-linux-x86_64.tar.gz"
NOTICES = (
    "LICENSE",
    "NOTICE",
    "LICENSES/LicenseRef-CIG-Assets.txt",
    "crates/sc-streamdeck/assets/fonts/OFL.txt",
    "THIRD_PARTY_LICENSES.md",
    "THIRD_PARTY_NOTICES.txt",
    "TRADEMARKS.md",
)


def build(stage, jobs):
    env = os.environ.copy()
    env["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join(
        (
            "-Ctarget-feature=+crt-static",
            f"--remap-path-prefix={ROOT}=/stardeck",
            f"--remap-path-prefix={Path.home()}=/build",
        )
    )
    common = ["--locked", "--release", "--jobs", str(jobs), "--target", TARGET]

    def cargo(command, *args):
        subprocess.run(["cargo", command, *common, *args], cwd=ROOT, env=env, check=True)

    cargo("build", "-p", "sc-streamdeck", "--bin", "sc-streamdeck",
          "--features", "streamcontroller-package")
    metadata = subprocess.check_output(
        ["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"],
        cwd=ROOT, env=env, text=True,
    )
    target_dir = Path(json.loads(metadata)["target_directory"])
    plugin = stage / PLUGIN
    shutil.copytree(
        ROOT / "streamcontroller" / PLUGIN,
        plugin,
        ignore=shutil.ignore_patterns("__pycache__", "*.pyc"),
    )
    assets = plugin / "stardeck-assets"
    cargo("run", "-p", "xtask", "--", "stream-controller-assets", "--out", str(assets))
    shutil.copytree(ROOT / "com.cloudimperiumgames.stardeck.sdPlugin/layouts", assets / "layouts")
    (plugin / "bin").mkdir()
    shutil.copyfile(target_dir / TARGET / "release/sc-streamdeck", plugin / "bin/sc-streamdeck")
    (plugin / "licenses").mkdir()
    for name in NOTICES:
        shutil.copyfile(ROOT / name, plugin / "licenses" / Path(name).name)
    shutil.copyfile(ROOT / "streamcontroller/README.md", plugin / "README.md")


def write_archive(stage, output):
    with output.open("wb") as file, gzip.GzipFile(filename="", mode="wb", fileobj=file, mtime=0) as zipped:
        with tarfile.open(fileobj=zipped, mode="w") as archive:
            for path in sorted((stage / PLUGIN).rglob("*")):
                relative = path.relative_to(stage)
                if path.is_symlink() or not (path.is_dir() or path.is_file()):
                    raise ValueError(f"Unexpected package member: {relative}")
                entry = archive.gettarinfo(str(path), arcname=relative.as_posix())
                executable = relative.parts == (PLUGIN, "bin", "sc-streamdeck")
                entry.mode = 0o755 if path.is_dir() or executable else 0o644
                entry.uid = entry.gid = entry.mtime = 0
                entry.uname = entry.gname = ""
                if entry.isfile():
                    with path.open("rb") as source:
                        archive.addfile(entry, source)
                else:
                    archive.addfile(entry)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--jobs", type=int, default=2)
    parser.add_argument("--output", type=Path, default=ROOT / "dist" / ARCHIVE)
    args = parser.parse_args()
    if args.jobs < 1:
        parser.error("--jobs must be positive")
    output = args.output.resolve()
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="streamcontroller-package-", dir=output.parent) as tmp:
        stage = Path(tmp)
        build(stage, args.jobs)
        artifact = stage / ARCHIVE
        write_archive(stage, artifact)
        artifact.replace(output)
    print(output)


if __name__ == "__main__":
    main()
