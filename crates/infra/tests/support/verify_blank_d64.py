"""Check a newly created blank D64 on a physical Ultimate with an idle C64 and empty drive A.

Usage: python verify_blank_d64.py HOST /SD/new-test.d64 "DISK LABEL" ID
Loads the real DOS directory through BASIC, saves a short BASIC program, clears
it from BASIC, then reloads and runs it after ejecting and remounting the image.
The saved program and created image are kept. Drive A is left empty.
"""

import argparse
import json
import re
import time
import uuid
from pathlib import PurePosixPath
from urllib.error import HTTPError
from urllib.parse import urlencode
from urllib.request import ProxyHandler, Request, build_opener


def verify(host, image, label, disk_id):
    if not image.startswith("/") or not image.lower().endswith(".d64"):
        raise ValueError("Supply the absolute device path of the new test D64")
    if not re.fullmatch(r"[A-Z0-9 -]{1,16}", label) or not re.fullmatch(r"[A-Z0-9]{2}", disk_id):
        raise ValueError("This verifier expects uppercase ASCII test labels and an alphanumeric ID")
    opener = build_opener(ProxyHandler({}))

    def request(route, method="GET", **params):
        query = "?" + urlencode(params) if params else ""
        req = Request(f"http://{host}/v1/{route}{query}", method=method)
        try:
            with opener.open(req, timeout=10) as res:
                return res.read()
        except HTTPError as error:
            raise RuntimeError(f"{route}: {error.code} {error.read().decode(errors='replace')}") from error

    def command(route, method="GET", **params):
        reply = json.loads(request(route, method, **params))
        if reply.get("errors"):
            raise RuntimeError(f"{route}: {reply['errors']}")
        return reply

    def memory(address, length):
        data = request("machine:readmem", address=f"{address:04x}", length=length)
        if len(data) != length:
            raise RuntimeError("Incomplete C64 RAM read")
        return data

    def write(address, data):
        command("machine:writemem", "PUT", address=f"{address:04x}", data=data.hex())

    def screen():
        data = memory(0x0400, 1000)
        cells = "".join(chr(64 + c) if 1 <= c <= 26 else chr(c) if 32 <= c <= 63 else " "
                        for c in (v & 127 for v in data))
        return [row for i in range(0, 1000, 40) if (row := cells[i:i + 40].strip())]

    def until(check, message, timeout=20):
        deadline = time.monotonic() + timeout
        while not check():
            if time.monotonic() >= deadline:
                raise RuntimeError(f"{message}. C64 screen: {screen()}")
            time.sleep(0.08)

    def keyboard(data):
        # Insert PETSCII into the KERNAL keyboard queue, as if typed at BASIC.
        # Publish the count only after filling its ten-byte buffer.
        for start in range(0, len(data), 10):
            chunk = data[start:start + 10]
            until(lambda: memory(0x00C6, 1) == b"\0", "C64 keyboard is busy")
            write(0x0277, chunk)
            write(0x00C6, bytes([len(chunk)]))
        until(lambda: memory(0x00C6, 1) == b"\0", "C64 did not consume the test input")

    def basic(text, *, expect_ready=True):
        keyboard(b"\x93")  # clear the screen so an older READY cannot satisfy this command
        until(lambda: not screen(), "Expected cleared BASIC screen")
        keyboard(text.encode("ascii") + b"\r")
        if not expect_ready:  # storing a numbered BASIC line returns directly to the input prompt
            return
        until(lambda: "READY." in screen(), f"BASIC did not finish {text}")
        rows = screen()
        if any(row.startswith("?") for row in rows):
            raise RuntimeError(f"{text}: {rows}")
        return rows

    def drive():
        devices = command("drives")["drives"]
        bus8 = [(key, device) for slot in devices for key, device in slot.items()
                if device.get("enabled") and device.get("bus_id") == 8]
        if len(bus8) != 1 or bus8[0][0] != "a":
            raise RuntimeError("The test requires drive A to be the only enabled device at IEC 8")
        value = bus8[0][1]
        return str(PurePosixPath(value["image_path"]) / value["image_file"]) if value["image_file"] else ""

    def mount(mode):
        if drive():
            raise RuntimeError("Drive A is already occupied")
        command("drives/a:mount", "PUT", image=image, type="d64", mode=mode)
        if drive().casefold() != image.casefold():
            raise RuntimeError("Drive A did not report the requested disk")

    def eject():
        deadline = time.monotonic() + 20
        while drive().casefold() == image.casefold():
            try:
                command("drives/a:remove", "PUT")
                break
            except RuntimeError as error:
                if "modified" not in str(error).lower() or time.monotonic() >= deadline:
                    raise
                time.sleep(0.5)
        if drive():
            raise RuntimeError("Unexpected image in drive A after eject")

    def program_bytes():
        start = int.from_bytes(memory(0x2B, 2), "little")
        end = int.from_bytes(memory(0x2D, 2), "little")
        if start != 0x0801 or not 2 <= end - start <= 512:
            raise RuntimeError("Unexpected BASIC program bounds")
        return memory(start, end - start)

    rows = screen()
    # BASIC can leave its last executed line in CURLIN even after printing READY.
    # BLNSW is zero while the KERNAL editor is accepting keyboard input.
    if not rows or rows[-1] != "READY." or memory(0xCC, 1) != b"\0" or drive():
        raise RuntimeError("Start with an idle C64 BASIC prompt and empty drive A")
    token = uuid.uuid4().hex[:8].upper()
    program = "MC-" + token
    marker = "MC LOAD OK " + token
    try:
        mount("readwrite")
        basic('LOAD "$",8')
        listing = basic("LIST")
        header = next((r for r in listing if re.fullmatch(r'0\s+"' + re.escape(label) + r'\s*"\s+' + re.escape(disk_id) + r'\s+2A', r)), None)
        if not header or "664 BLOCKS FREE." not in listing:
            raise RuntimeError(f"Unexpected blank directory: {listing}")
        print(f"C64 directory: {header} / 664 BLOCKS FREE.", flush=True)
        basic("NEW")
        basic(f'10 PRINT"{marker}"', expect_ready=False)
        until(lambda: marker.encode() in program_bytes(), "BASIC did not store the test program")
        expected = program_bytes()
        saved = basic(f'SAVE"{program}",8')
        if not any(row.startswith("SAVING ") for row in saved):
            raise RuntimeError(f"Missing BASIC SAVE acknowledgement: {saved}")
        basic("NEW")
        if program_bytes() != b"\0\0":
            raise RuntimeError("NEW did not clear the BASIC program")
        print(f'Saved "{program}" through BASIC, then cleared it from BASIC RAM.', flush=True)
        eject()
        mount("readonly")
        basic(f'LOAD"{program}",8')
        if program_bytes() != expected:
            raise RuntimeError("Reloaded BASIC bytes differ from the original program")
        if marker not in basic("RUN"):
            raise RuntimeError("Running the reloaded program did not print its marker")
        print(f'Remounted, then loaded "{program}". All {len(expected)} BASIC bytes matched; RUN printed "{marker}".', flush=True)
    finally:
        if drive().casefold() == image.casefold():
            eject()
    print(f"Drive A empty; saved disk remains at {image}.", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("host", "image", "label", "disk_id"):
        parser.add_argument(name)
    args = parser.parse_args()
    verify(args.host, args.image, args.label, args.disk_id)
