"""Verify an F5-imported spare on a physical C64 Ultimate through IEC device 8.

Usage: python verify_ultimate_iec.py HOST /SD/spare.d64 PROGRAM.prg BINARY.seq
Requires an idle C64 at its BASIC prompt and an empty, enabled drive A on bus 8.
The helper mounts the existing spare read-only, runs a tokenized BASIC reader,
compares the actual C64 RAM against the two local files, then ejects the spare.
"""

import argparse
import hashlib
import json
import re
import time
import uuid
from pathlib import Path
from urllib.parse import urlencode
from urllib.request import Request, urlopen


def basic_reader(names, marker):
    # GET# reads raw bytes via the KERNAL, including the PRG's two load-address
    # bytes. GET# returns an empty BASIC string for NUL. ST carries the IEC EOI.
    lines = [
        (10, b'\x99\xc7(147)'),
        (20, b'F\xb20:\x9f2,8,2,"0:' + names[0] + b',P,R":\x8d200'),
        (30, b'F\xb21:\x9f2,8,2,"0:' + names[1] + b',S,R":\x8d200'),
        (40, b'\x99"' + marker.encode("ascii") + b'":\x80'),
        (200, b'I\xb20'),
        (210, b'\xa1#2,A$:S\xb2ST:B\xb20:\x8b\xc3(A$)\xa7B\xb2\xc6(A$)'),
        (220, b'\x9724576\xaa1024\xacF\xaaI,B:I\xb2I\xaa1'),
        (230, b'\x8b S\xb20 \xaf I\xb31024 \xa7 210'),
        (240, b'\xa02:H\xb2\xb5(I\xad256)'),
        (250, b'\x9726624\xaa3\xacF,H:\x9726625\xaa3\xacF,I\xab256\xacH'),
        (260, b'\x9726626\xaa3\xacF,S:\x8e'),
    ]
    program = bytearray(b"\x01\x08")
    for number, text in lines:
        next_address = 0x0801 + len(program) - 2 + len(text) + 5
        program += next_address.to_bytes(2, "little") + number.to_bytes(2, "little") + text + b"\0"
    return bytes(program + b"\0\0")


def verify(host, spare, sources, wait_before_eject=False):
    if not spare.startswith("/") or not spare.lower().endswith(".d64"):
        raise ValueError("Give the absolute path to the spare D64 on the Ultimate")
    names = [file.stem.upper() for file in sources]
    if any(not re.fullmatch(r"[A-Z0-9 -]{1,16}", name) for name in names):
        raise ValueError("Use unambiguous test filenames of 1–16 ASCII letters, digits, spaces or dashes")
    if [file.suffix.lower() for file in sources] != [".prg", ".seq"]:
        raise ValueError("Pass the local PRG followed by the local SEQ")
    expected = [file.read_bytes() for file in sources]
    if any(not 0 < len(data) < 1024 for data in expected):
        raise ValueError("Each test payload must fit in its 1 KiB capture buffer")

    def request(route, query=None, method="GET", body=None, headers=None):
        url = f"http://{host}/v1/{route}"
        if query:
            url += "?" + urlencode(query)
        req = Request(url, data=body, method=method, headers=headers or {})
        with urlopen(req, timeout=10) as response:
            return response.read()

    def command(route, **kwargs):
        result = json.loads(request(route, **kwargs))
        if result.get("errors"):
            raise RuntimeError(result["errors"])
        return result

    def drive_a():
        slots = command("drives")["drives"]
        for slot in slots:
            for key, item in slot.items():
                if key != "a" and item.get("enabled") and item.get("bus_id") == 8:
                    raise RuntimeError("Another enabled device is on IEC bus 8")
        value = next(slot["a"] for slot in slots if "a" in slot)
        if not value["enabled"] or value["bus_id"] != 8:
            raise RuntimeError("Drive A must be enabled on bus 8")
        filename = value.get("image_file", "")
        if not filename or filename.startswith("/"):
            return filename
        return value["image_path"].rstrip("/") + "/" + filename

    def memory(address, size):
        data = request("machine:readmem", {"address": f"{address:04x}", "length": size})
        if len(data) != size:
            raise RuntimeError("Incomplete C64 memory response")
        return data

    def screen():
        data = memory(0x0400, 1000)
        return ["".join(chr(v + 64) if 1 <= v <= 26 else chr(v) if 32 <= v <= 63 else " "
                        for v in (b & 127 for b in data[i:i+40])).strip()
                for i in range(0, 1000, 40)]

    marker = "MC IEC " + uuid.uuid4().hex[:8].upper()
    # BASIC's current line has a high byte of $ff in direct mode.
    if "READY." not in screen() or memory(0x39, 2)[1] != 0xff or drive_a():
        raise RuntimeError("The check requires an idle BASIC prompt and empty drive A")
    try:
        command("drives/a:mount", query={"image": spare, "type": "d64", "mode": "readonly"}, method="PUT")
        if drive_a().casefold() != spare.casefold():
            raise RuntimeError("Drive A did not mount the requested spare")
        command("runners:run_prg", method="POST", body=basic_reader([n.encode("ascii") for n in names], marker),
                headers={"Content-Type": "application/octet-stream",
                         "Content-Disposition": f'attachment; filename="mc-iec-{marker[-8:]}.prg"'})
        deadline = time.monotonic() + 90
        while marker not in (rows := screen()):
            errors = [row for row in rows if row.startswith("?") and "ERROR" in row]
            if errors or time.monotonic() >= deadline:
                raise RuntimeError(f"C64 read did not finish: {errors or 'timeout'}")
            time.sleep(0.4)
        captured = memory(0x6000, 2054)
        for i, (file, data) in enumerate(zip(sources, expected)):
            hi, lo, status = captured[2048+i*3:2051+i*3]
            length = hi * 256 + lo
            if status != 64 or length != len(data) or captured[i*1024:i*1024+length] != data:
                raise RuntimeError(f"{file.name}: C64 read {length} bytes, IEC status {status}, expected {len(data)} bytes")
            print(f"C64 IEC 8 read {file.name}: {length} identical bytes, SHA-256 {hashlib.sha256(data).hexdigest()}")
        if wait_before_eject:
            input("Spare mounted read-only. Verify that F5 refuses an edit, then press Enter to eject. ")
    finally:
        if drive_a().casefold() == spare.casefold():
            command("drives/a:remove", method="PUT")
            if drive_a():
                raise RuntimeError("Drive A is not empty after eject")
            print(f"Ejected {spare}; spare remains on the Ultimate")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("host")
    parser.add_argument("spare")
    parser.add_argument("program", type=Path)
    parser.add_argument("sequential", type=Path)
    parser.add_argument("--wait-before-eject", action="store_true",
                        help="keep the verified spare mounted while checking the GUI's mounted-disk refusal")
    args = parser.parse_args()
    verify(args.host, args.spare, [args.program, args.sequential], args.wait_before_eject)
