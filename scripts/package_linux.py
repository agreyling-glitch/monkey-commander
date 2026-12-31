#!/usr/bin/env python3
"""Package the verified output of scripts/build_linux.py on Ubuntu 24.04."""

import gzip
import hashlib
import io
import re
import tarfile
import tempfile
import tomllib
from pathlib import Path

from build_linux import PROJECT, check_abi, output


def package():
    version = tomllib.loads((PROJECT / "Cargo.toml").read_text(encoding="utf-8"))["package"]["version"]
    if not re.fullmatch(r"\d+\.\d+\.\d+", version):
        raise ValueError(f"Expected a final release version, got {version!r}")
    release = PROJECT / "release"
    binary = release / "monkey-commander"
    check_abi(binary)
    if "Advanced Micro Devices X86-64" not in output("readelf", "-h", binary):
        raise ValueError("Expected an x86-64 Linux executable")
    build_time = int(binary.stat().st_mtime)
    executable = binary.read_bytes()
    # The Linux Help menu embeds Cargo's version in the update URL.
    if f"commander.monkeytactics.com/?installed={version}#".encode() not in executable:
        raise ValueError(f"Rebuild release/monkey-commander for version {version} before packaging")

    folder = f"monkey-commander-v{version}-linux-x86_64"
    name = f"{folder}.tar.gz"
    readme = (PROJECT / "installer/README-Linux.txt").read_text(encoding="utf-8")
    files = {path: (PROJECT / path).read_bytes() for path in (
        "LICENSE", "THIRD-PARTY-NOTICES.txt", "assets/monkey-commander.svg",
        "installer/monkey-commander.desktop",
    )}
    files["README-Linux.txt"] = readme.replace("@VERSION@", version).encode()
    files["monkey-commander"] = executable

    # Keep the checksum stable across retries and omit build-machine owner names.
    with tempfile.TemporaryDirectory(dir=release) as tmp:
        archive = Path(tmp) / name
        with gzip.GzipFile(archive, "wb", mtime=build_time) as gz, tarfile.open(fileobj=gz, mode="w") as tar:
            for path, data in files.items():
                entry = tarfile.TarInfo(f"{folder}/{path}")
                entry.mode = 0o755 if path == "monkey-commander" else 0o644
                entry.mtime = build_time
                entry.size = len(data)
                tar.addfile(entry, io.BytesIO(data))
        with archive.open("rb") as stream:
            digest = hashlib.file_digest(stream, "sha256").hexdigest()
        checksum = archive.with_name(name + ".sha256")
        checksum.write_text(f"{digest}  {name}\n", encoding="ascii")
        archive.replace(release / name)
        checksum.replace(release / checksum.name)
    print(f"{digest}  {name}")


if __name__ == "__main__":
    package()
