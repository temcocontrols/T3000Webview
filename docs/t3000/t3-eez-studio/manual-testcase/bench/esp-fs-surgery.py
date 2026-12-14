#!/usr/bin/env python3
"""Read or damage one file inside the panel's SPIFFS UI partition, offline.

Measured on SN 1028 (ESP32-S3, 32 MB flash): the UI partition is `screen_data`
at 0x780000 (2 MB) and holds **SPIFFS** — not littlefs — with two slots inside
it (`/A/...`, `/B/...`), each holding `screens/*.json` and `images/*.json`, plus
`/commit.json` at the root:

    {"record":1,"slot":"A","revision":29,"start":"home_screen","crc":2398095984}

SPIFFS layout used here (verified against a dump of the real partition):

    page +0   u16 obj_id (LE)
    page +2   u16 span_ix (LE)
    page +4   u8  flags         0xf8 = live object index header, 0xfc = live data page
    page +8   u32 size (LE, in the index header page)
    page +12  u8  (0x01)
    page +13  name, NUL-terminated ("/A/screens/home_screen.json")
    data pages of object X carry obj_id = X & 0x7fff

    deleted objects show index 0x38 and data 0x7c — exactly what `delete` writes.

    python esp-fs-surgery.py --image fs-backup.bin list
    python esp-fs-surgery.py --image fs-backup.bin corrupt /A/screens/home_screen.json --bytes 251 --out fs-tc060.bin
    python esp-fs-surgery.py --image fs-backup.bin delete /commit.json --out fs-tc061.bin

The USB side (read the partition, write it back, reset) is `esp-fs-session.py`,
which calls this module.
"""

import argparse
import struct

PAGE = 256
FLAG_INDEX_LIVE = 0xF8
FLAG_INDEX_DELETED = 0x38
FLAG_DATA_LIVE = 0xFC
FLAG_DATA_DELETED = 0x7C
NAME_OFFSET = 13
SIZE_OFFSET = 8

DATA_SUBTYPES = {0x81: "fat", 0x82: "spiffs", 0x83: "littlefs"}


def parse_partition_table(table):
    """ESP32 partition table (0x8000, 4 KB): 32-byte entries starting with 0xAA50."""
    parts = []
    for i in range(0, len(table), 32):
        entry = table[i : i + 32]
        if len(entry) < 32 or entry[:2] != b"\xaa\x50":
            continue
        ptype, subtype = entry[2], entry[3]
        offset, size = struct.unpack("<II", entry[4:12])
        label = entry[12:28].rstrip(b"\x00").decode("ascii", "replace")
        if offset == 0 or size == 0:
            continue
        parts.append(
            {
                "type": ptype,
                "subtype": subtype,
                "kind": DATA_SUBTYPES.get(subtype, subtype),
                "offset": offset,
                "size": size,
                "label": label,
            }
        )
    return parts


def pages(image):
    """Yield (offset, obj_id, span_ix, flags) for every used page."""
    for off in range(0, len(image), PAGE):
        obj_id, span_ix = struct.unpack_from("<HH", image, off)
        flags = image[off + 4]
        if flags & 0x01:  # erased flash reads 0xff: USED is 0 on a written page
            continue
        yield off, obj_id, span_ix, flags


def objects(image):
    """Live objects: {name: {"index": offset, "obj": data obj id, "size": n, "data": [offsets]}}"""
    found = {}
    data_pages = {}
    for off, obj_id, _span, flags in pages(image):
        if flags == FLAG_INDEX_LIVE:
            raw = image[off + NAME_OFFSET : off + PAGE]
            name = raw.split(b"\x00", 1)[0].decode("ascii", "ignore")
            if not name.startswith("/"):
                continue
            size = struct.unpack_from("<I", image, off + SIZE_OFFSET)[0]
            found[name] = {"index": off, "obj": obj_id & 0x7FFF, "size": size, "data": []}
        elif flags == FLAG_DATA_LIVE:
            data_pages.setdefault(obj_id, []).append(off)
    for info in found.values():
        info["data"] = sorted(data_pages.get(info["obj"], []))
    return found


def target(image, path):
    objs = objects(image)
    name = path if path.startswith("/") else "/" + path
    if name not in objs:
        close = [n for n in objs if n.endswith(name)]
        if len(close) == 1:
            name = close[0]
        else:
            raise SystemExit(f"no live object {name} (have: {', '.join(sorted(objs)[:6])}...)")
    return name, objs[name]


def corrupt(image, path, count):
    """Zero `count` payload bytes from the object's first data page."""
    name, info = target(image, path)
    if not info["data"]:
        raise SystemExit(f"{name} has no live data pages")
    first = info["data"][0]
    end = min(first + PAGE, first + 5 + count)
    image[first + 5 : end] = b"\x00" * (end - first - 5)
    return name, first + 5, end


def delete(image, path):
    """Mark the object deleted the way SPIFFS does: data 0xfc -> 0x7c, index 0xf8 -> 0x38."""
    name, info = target(image, path)
    image[info["index"] + 4] = FLAG_INDEX_DELETED
    for off in info["data"]:
        image[off + 4] = FLAG_DATA_DELETED
    return name, info["index"], info["data"]


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--image", required=True, help="partition dump, e.g. fs-backup.bin")
    ap.add_argument("--out", help="write the edited image here (default: <image>.edit.bin)")
    ap.add_argument("--bytes", type=int, default=251, help="corrupt: payload bytes to zero")
    ap.add_argument("command", choices=["list", "corrupt", "delete"])
    ap.add_argument("path", nargs="?")
    args = ap.parse_args()

    image = bytearray(open(args.image, "rb").read())
    if args.command == "list":
        for name, info in sorted(objects(image).items()):
            print(f"  {name:<48} {info['size']:>7} B  {len(info['data']):>3} data page(s)")
        return

    if not args.path:
        ap.error(f"{args.command} needs a path")
    if args.command == "corrupt":
        name, start, end = corrupt(image, args.path, args.bytes)
        print(f"{name}: zeroed bytes {start}..{end - 1}")
    else:
        name, index, data = delete(image, args.path)
        print(f"{name}: deleted (index page {index}, {len(data)} data page(s))")

    out = args.out or (args.image.rsplit(".bin", 1)[0] + ".edit.bin")
    open(out, "wb").write(image)
    print(f"written {out} ({len(image)} B)")


if __name__ == "__main__":
    main()
