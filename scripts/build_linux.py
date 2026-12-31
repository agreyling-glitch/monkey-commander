#!/usr/bin/env python3
"""Build the x86-64 Linux release with Ubuntu 22.04's glibc 2.35 ABI."""

import os
import platform
import re
import subprocess
import tempfile
from pathlib import Path

PROJECT = Path(__file__).resolve().parents[1]
ARCH = "x86_64-linux-gnu"
PACKAGES = ("libc6", "libc6-dev", "linux-libc-dev", "libgcc-s1",
            "libssl3", "libssl-dev", "libasound2", "libasound2-dev")


def output(*args):
    return subprocess.check_output(args, text=True, env={**os.environ, "LC_ALL": "C"})


def jammy_sysroot(work):
    """Use private APT lists and the Ubuntu archive keyring. Never install packages."""
    for directory in ("lists/partial", "archives/partial", "empty", "sysroot"):
        (work / directory).mkdir(parents=True)
    config = work / "apt.conf"
    config.write_text(f'Dir::Etc::parts "{work}/empty";\nDir::Etc::main "/dev/null";\n')
    (work / "ubuntu.list").write_text("".join(
        "deb [arch=amd64 signed-by=/usr/share/keyrings/ubuntu-archive-keyring.gpg] "
        f"https://archive.ubuntu.com/ubuntu {suite} main\n"
        for suite in ("jammy", "jammy-updates", "jammy-security")
    ))
    apt = ["apt-get", "-o", f"Dir::Etc::sourcelist={work}/ubuntu.list",
           "-o", f"Dir::Etc::sourceparts={work}/empty", "-o", "Dir::State::status=/dev/null",
           "-o", f"Dir::State::lists={work}/lists", "-o", f"Dir::Cache::archives={work}/archives",
           "-o", "Dir::Cache::pkgcache=", "-o", "Dir::Cache::srcpkgcache=",
           "-o", "Acquire::Languages=none", "-o", "APT::Update::Error-Mode=any"]
    for args in (["update"], ["download", *PACKAGES]):
        subprocess.run(apt + args, cwd=work, check=True, env={**os.environ, "APT_CONFIG": str(config)})

    root = work / "sysroot"
    for deb in sorted(work.glob("*.deb")):
        subprocess.run(["dpkg-deb", "-x", deb, root], check=True)
    # Absolute loader symlinks in the packages would resolve to the build host.
    for link in root.rglob("*"):
        if link.is_symlink() and link.readlink().is_absolute():
            target = root / link.readlink().relative_to("/")
            if not target.resolve().is_relative_to(root) or not target.is_file():
                raise RuntimeError(f"Unexpected package symlink: {link}")
            link.unlink()
            link.symlink_to(os.path.relpath(target, link.parent))
    return root


def check_abi(binary):
    # Include WEAK version needs. Mint warns about these even when the program runs.
    versions = set(re.findall(r"Name: GLIBC_(\S+)", output("readelf", "-WV", binary)))
    unsupported = sorted(v for v in versions if not re.fullmatch(r"\d+(\.\d+)+", v)
                         or tuple(map(int, v.split("."))) > (2, 35))
    if not versions or unsupported:
        raise RuntimeError(f"Missing or incompatible glibc version information: {unsupported}")
    if re.search(r"\((RPATH|RUNPATH)\)", output("readelf", "-Wd", binary)):
        raise RuntimeError("Unexpected runtime library search path in release executable")


def build(work):
    root = jammy_sysroot(work)
    lib = root / "lib" / ARCH
    dev = root / "usr/lib" / ARCH
    linker = work / "jammy-cc"
    # Put target startup objects and libraries ahead of host paths from pkg-config.
    linker.write_text(
        '#!/bin/sh\nset -eu\nroot="$(dirname "$0")/sysroot"\n'
        f'exec cc "--sysroot=$root" "-B$root/usr/lib/{ARCH}/" '
        f'"-L$root/usr/lib/{ARCH}" "-L$root/lib/{ARCH}" "$@"\n'
    )
    linker.chmod(0o700)
    deps = work / "link.d"
    subprocess.run(["cargo", "rustc", "--release", "--locked", "--bin", "monkey-commander",
                    "--", "-C", f"linker={linker}", "-C", f"link-arg=-Wl,--dependency-file={deps}"],
                   check=True)
    inputs = deps.read_text()
    for path in (dev / "Scrt1.o", lib / "libc.so.6", lib / "libm.so.6"):
        if str(path) not in inputs:
            raise RuntimeError(f"Link did not use {path}")

    binary = Path(os.environ.get("CARGO_TARGET_DIR", "target")) / "release/monkey-commander"
    check_abi(binary)
    loader = root / "lib64/ld-linux-x86-64.so.2"
    subprocess.run([loader, "--library-path", f"{dev}:{lib}", "--list", binary], check=True)
    subprocess.run(["install", "-Dm755", binary, "release/monkey-commander"], check=True)
    print("Verified glibc 2.35 target: release/monkey-commander")


if __name__ == "__main__":
    if platform.system() != "Linux" or platform.machine() != "x86_64":
        raise SystemExit("Run on x86-64 Ubuntu with the native Rust toolchain.")
    os.chdir(PROJECT)
    with tempfile.TemporaryDirectory(prefix="mc-jammy-") as tmp:
        build(Path(tmp).resolve())
