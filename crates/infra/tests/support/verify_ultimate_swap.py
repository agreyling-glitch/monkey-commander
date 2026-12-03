"""Read disk 1, disk 2, then disk 1 on one running physical C64 BASIC program.

Mount the first spare read-only in drive A using Monkey Commander, then run:
  python -u verify_ultimate_swap.py HOST /SD/first.d64 "LABEL ONE" /SD/second.d64 "LABEL TWO"
This helper requires BASIC READY and IEC device 8. At its prompts, use Next disk
and Previous disk in Monkey Commander. The helper never mounts or ejects media.
"""

import argparse
import json
import re
import time
import uuid
from pathlib import PurePosixPath
from urllib.parse import urlencode
from urllib.request import ProxyHandler, Request, build_opener


GATE = 0xC100
DONE = GATE + 1
HISTORY = GATE + 16


def basic_probe(marker):
    # Source and tokens for the small BASIC V2 program uploaded for this test.
    # Clear the history at startup. A reset, stop, or fresh RUN between swaps
    # cannot produce the three ordered samples in this program's original run.
    lines = [
        (10, f'PRINT CHR$(147);"{marker}"'),
        (20, f"POKE {GATE},0:POKE {DONE},0"),
        (30, f"FOR I=0 TO 47:POKE {HISTORY}+I,0:NEXT"),
        (40, "FOR N=1 TO 3"),
        (50, f"IF PEEK({GATE})=255 THEN 950"),
        (60, f"IF PEEK({GATE})<>N THEN 50"),
        (70, 'OPEN 2,8,0,"$":I=0'),
        (80, "GET#2,A$:I=I+1:IF ST<>0 OR I>40 THEN 900"),
        (90, "IF A$<>CHR$(34) THEN 80"),
        (100, 'L$="":FOR J=0 TO 15'),
        (110, "GET#2,A$:IF ST<>0 THEN 900"),
        (120, f"L$=L$+A$:POKE {HISTORY}+(N-1)*16+J,ASC(A$+CHR$(0))"),
        (130, "NEXT J:CLOSE 2:PRINT N;L$"),
        (140, f"POKE {DONE},N:NEXT N"),
        (150, 'PRINT "MC SWAP COMPLETE":END'),
        (900, 'CLOSE 2:PRINT "MC SWAP IEC ERROR":END'),
        (950, 'PRINT "MC SWAP STOPPED":END'),
    ]
    tokens = {
        "END": 0x80, "FOR": 0x81, "NEXT": 0x82, "IF": 0x8B, "POKE": 0x97,
        "PRINT": 0x99, "OPEN": 0x9F, "CLOSE": 0xA0, "GET": 0xA1, "TO": 0xA4,
        "THEN": 0xA7, "+": 0xAA, "-": 0xAB, "*": 0xAC, "OR": 0xB0,
        ">": 0xB1, "=": 0xB2, "<": 0xB3, "PEEK": 0xC2, "ASC": 0xC6, "CHR$": 0xC7,
    }
    pattern = re.compile(r'"[^"]*"|' + "|".join(re.escape(k) for k in sorted(tokens, key=len, reverse=True)))
    data = bytearray(b"\x01\x08")
    for number, text in lines:
        body = pattern.sub(lambda m: chr(tokens[m[0]]) if m[0] in tokens else m[0], text).encode("latin1")
        address = 0x0801 + len(data) - 2 + len(body) + 5
        data += address.to_bytes(2, "little") + number.to_bytes(2, "little") + body + b"\0"
    return data + b"\0\0"


def verify(host, paths, labels):
    opener = build_opener(ProxyHandler({}))

    def request(route, method="GET", body=None, headers=None, **params):
        url = f"http://{host}/v1/{route}" + ("?" + urlencode(params) if params else "")
        with opener.open(Request(url, method=method, data=body, headers=headers or {}), timeout=10) as response:
            return response.read()

    def command(*args, **kwargs):
        data = json.loads(request(*args, **kwargs))
        if data.get("errors"):
            raise RuntimeError(data["errors"])
        return data

    def memory(address, length):
        data = request("machine:readmem", address=f"{address:04x}", length=length)
        if len(data) != length:
            raise RuntimeError("Incomplete C64 memory read")
        return data

    def signal(phase):
        command("machine:writemem", "PUT", address=f"{GATE:04x}", data=f"{phase:02x}")

    def screen():
        data = memory(0x0400, 1000)
        return ["".join(chr(c + 64) if 1 <= c <= 26 else chr(c) if 32 <= c <= 63 else " "
                        for c in (v & 127 for v in data[i:i + 40])).strip() for i in range(0, 1000, 40)]

    def check_drive(path):
        slots = [(key, dev) for item in command("drives")["drives"] for key, dev in item.items()
                 if dev.get("enabled") and dev.get("bus_id") == 8]
        if len(slots) != 1 or slots[0][0] != "a":
            raise RuntimeError("Expected drive A to be the only enabled IEC device 8")
        drive = slots[0][1]
        mounted = PurePosixPath(drive.get("image_path", "")) / drive.get("image_file", "")
        if str(mounted).casefold() != path.casefold():
            raise RuntimeError(f"Expected {path} in drive A, found {mounted}")

    def wait(check, message, timeout=20):
        until = time.monotonic() + timeout
        while not check():
            if time.monotonic() >= until:
                raise RuntimeError(f"{message}. Screen: {[row for row in screen() if row]}")
            time.sleep(0.15)

    for path, label in zip(paths, labels):
        if not path.startswith("/") or not path.lower().endswith(".d64") or not re.fullmatch(r"[A-Z0-9 -]{1,16}", label):
            raise ValueError("Supply full Ultimate paths and 1–16 character uppercase ASCII disk labels")
    if paths[0].casefold() == paths[1].casefold() or labels[0] == labels[1]:
        raise ValueError("The two spares must have distinct paths and labels")
    check_drive(paths[0])
    rows = screen()
    # The initial C64 BASIC boot prompt can leave the current line as zero.
    if "READY." not in rows or (memory(0x39, 2)[1] != 0xFF and memory(0x0801, 2) != b"\0\0"):
        raise RuntimeError("Expected an idle BASIC prompt before starting the test")
    marker = "MC SWAP " + uuid.uuid4().hex[:8].upper()
    command("runners:run_prg", "POST", bytes(basic_probe(marker)), {
        "Content-Type": "application/octet-stream", "Content-Disposition": f'attachment; filename="{marker[-8:]}.prg"',
    })
    wait(lambda: marker in screen() and memory(0x39, 2) in (b"\x32\0", b"\x3c\0"), "Probe did not enter its wait loop")
    try:
        for phase, which in enumerate([0, 1, 0], 1):
            if phase > 1:
                action = "Next disk" if phase == 2 else "Previous disk"
                input(f"Use {action} in Monkey Commander, then press Enter here. ")
            check_drive(paths[which])
            if marker not in screen() or memory(DONE, 1)[0] != phase - 1:
                raise RuntimeError("The running probe or its phase changed between disk swaps")
            signal(phase)
            wait(lambda: memory(DONE, 1)[0] == phase, f"C64 did not finish IEC read {phase}")
            history = memory(HISTORY, 16 * phase)
            observed = [history[i:i + 16].rstrip(b" \xa0").decode("ascii") for i in range(0, len(history), 16)]
            expected = [labels[i] for i in (0, 1, 0)[:phase]]
            if observed != expected:
                raise RuntimeError(f"C64 read {observed}, expected {expected}")
            print(f"{marker}, IEC device 8, completed reads {phase}: {' -> '.join(observed)}", flush=True)
        wait(lambda: "MC SWAP COMPLETE" in screen() and "READY." in screen(), "Probe did not finish at BASIC")
    finally:
        if marker in screen() and memory(0x39, 2) in (b"\x32\0", b"\x3c\0"):
            signal(255)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("host", "first_path", "first_label", "second_path", "second_label"):
        parser.add_argument(arg)
    args = parser.parse_args()
    verify(args.host, [args.first_path, args.second_path], [args.first_label, args.second_label])
