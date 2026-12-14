#!/usr/bin/env python3
"""One USB download-mode session against the panel's SPIFFS UI partition.

The board has no auto-reset wiring, so entering download mode takes a human
(BOOT/IO0 held while the panel powers up) and the flasher stub does not answer a
second esptool run. This script therefore connects **once**, keeps the session
open for read + edit + write, and hard-resets at the end. The image editing
itself is `esp-fs-surgery.py` (SPIFFS, measured layout — see that file).

    python esp-fs-session.py --port COM5 info
    python esp-fs-session.py --port COM5 backup --out fs-backup.bin
    python esp-fs-session.py --port COM5 list
    python esp-fs-session.py --port COM5 corrupt /A/screens/home_screen.json --bytes 251
    python esp-fs-session.py --port COM5 delete /commit.json
    python esp-fs-session.py --port COM5 restore --in fs-backup.bin
"""

import argparse
import importlib.util
import os
import sys

import esptool

HERE = os.path.dirname(os.path.abspath(__file__))


def load_surgery():
    spec = importlib.util.spec_from_file_location("fsx", os.path.join(HERE, "esp-fs-surgery.py"))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--port", default="COM5")
    ap.add_argument("--baud", type=int, default=460800)
    ap.add_argument("command", choices=["info", "list", "backup", "corrupt", "delete", "restore"])
    ap.add_argument("path", nargs="?")
    ap.add_argument("--bytes", type=int, default=251, help="corrupt: payload bytes to zero")
    ap.add_argument("--out", help="backup destination")
    ap.add_argument("--in", dest="src", help="image to write back (restore)")
    ap.add_argument("--keep-download-mode", action="store_true")
    args = ap.parse_args()

    fsx = load_surgery()

    print(f"connecting to {args.port} (no reset — the chip must already be in download mode)")
    esp = esptool.detect_chip(port=args.port, baud=115200, connect_mode="no-reset", connect_attempts=7)
    esp = esptool.cmds.run_stub(esp)
    try:
        esp.change_baud(args.baud)
    except Exception as err:  # noqa: BLE001 - stay at 115200 if the stub refuses
        print(f"(staying at 115200: {err})")

    table = esptool.cmds.read_flash(esp, 0x8000, 0x1000)
    parts = fsx.parse_partition_table(table)
    if args.command == "info":
        for p in parts:
            print(f"  {p['label']:<16} type {p['type']}/{p['kind']}  offset 0x{p['offset']:06x}  size {p['size']} B")
        return
    part = next((p for p in parts if p["label"].lower() == "screen_data"), None)
    if not part:
        sys.exit("no screen_data partition in the table")
    offset, size = part["offset"], part["size"]
    print(f"partition '{part['label']}' at 0x{offset:06x}, {size} B")

    if args.command == "restore":
        src = args.src or args.out
        if not src:
            sys.exit("restore needs --in <image>.bin")
        data = open(src, "rb").read()
        if len(data) != size:
            sys.exit(f"{src} is {len(data)} B, the partition is {size} B")
        esptool.cmds.write_flash(esp, [(offset, data)])
        print(f"wrote {src} ({len(data)} B)")
    else:
        image = bytearray(esptool.cmds.read_flash(esp, offset, size))
        print(f"read {len(image)} B")
        backup = args.out or "fs-backup.bin"
        if not os.path.exists(backup):
            open(backup, "wb").write(image)
            print(f"saved the untouched partition to {backup}")

        if args.command == "backup":
            open(backup, "wb").write(image)
            print(f"saved {backup}")
        elif args.command == "list":
            for name, info in sorted(fsx.objects(image).items()):
                print(f"  {name:<48} {info['size']:>7} B  {len(info['data']):>3} data page(s)")
        else:
            if not args.path:
                sys.exit(f"{args.command} needs a path")
            if args.command == "corrupt":
                name, start, end = fsx.corrupt(image, args.path, args.bytes)
                print(f"{name}: zeroed bytes {start}..{end - 1}")
            else:
                name, index, data = fsx.delete(image, args.path)
                print(f"{name}: deleted (index page {index}, {len(data)} data page(s))")
            open("_fs-edited.bin", "wb").write(image)
            esptool.cmds.write_flash(esp, [(offset, bytes(image))])
            print("wrote the edited partition back (hash verified by esptool above)")

    if not args.keep_download_mode:
        try:
            esp.hard_reset()
            print("hard reset requested — with no reset wiring, power-cycle the panel to boot it")
        except Exception as err:  # noqa: BLE001
            print(f"could not reset the chip ({err}); power-cycle the panel")


if __name__ == "__main__":
    main()
