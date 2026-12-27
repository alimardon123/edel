#!/usr/bin/env python3
"""Drives a QEMU VM's screen, keyboard, tablet and mouse for the desktop
tests (roadmap M4.1, M4.4), with the Python standard library only.

    qmp.py screendump FILE.png   save the screen as PNG (QEMU 7.1 or newer)
    qmp.py move X Y              move the pointer to pixel X, Y
    qmp.py nudge DX DY           move the pointer DX, DY with the mouse,
                                 which, unlike the tablet, can leave the
                                 first screen for the next (M5.2g)
    qmp.py click X Y             move the pointer to pixel X, Y and click
    qmp.py rightclick X Y        the same with the right button (M5.16b)
    qmp.py drag X Y TO_X TO_Y    press the left button at X, Y, move it to
                                 TO_X, TO_Y in steps and let go
    qmp.py carry X Y TO_X TO_Y   the same at a person's pace, for a drag
                                 from one program onto another
    qmp.py key KEY...            press each chord, such as ctrl-alt-t or ret
    qmp.py down KEY...           press and hold each key, such as alt
    qmp.py up KEY...             let go of each key (M5.3c)
    qmp.py type TEXT             type TEXT; \\n is Return
    qmp.py pixel FILE.png X Y    print the colour at X, Y as rrggbb
    qmp.py size FILE.png         print WIDTH HEIGHT
    qmp.py uniform FILE.png [X Y W H]
                                 print "uniform rrggbb" or "varied", for
                                 the whole screen or the W by H box at X, Y
    qmp.py find FILE.png X Y0 Y1 RRGGBB
                                 print the first Y from Y0 to Y1 in column X
                                 within 24 of RRGGBB in each channel, or
                                 none (M5.6a)
    qmp.py findlast FILE.png Y X0 X1 RRGGBB
                                 print the last X from X0 to X1 in row Y
                                 within 24 of RRGGBB in each channel, or
                                 none (M5.29)
    qmp.py where FILE.png X Y W H RRGGBB
                                 print "CX CY COUNT", the centre and number
                                 of the pixels in the W by H box at X, Y
                                 within 24 of RRGGBB in each channel, or
                                 none (M5.2j)
    qmp.py number FILE.png       print the number that the question before an
                                 install shows in the screen dump FILE.png, or
                                 "none" (M8.114)
    qmp.py status                print the VM's run state, such as running
                                 or suspended (M6.7)
    qmp.py wakeup                wake a suspended VM, as a key or lid
                                 would (QMP system_wakeup; M6.7)
    qmp.py plug ID FILE          plug the raw image FILE in as a removable
                                 USB stick named ID on the xhci bus (M6.6b)
    qmp.py unplug ID             pull that stick out (M8.118)
    qmp.py memory                print "IN_USE TOTAL" in MiB, the guest's
                                 memory in use (MemTotal less MemAvailable)
                                 as its virtio balloon driver reports it to
                                 the device balloon0, or "none" while it has
                                 reported nothing (desktop-memory.sh)

The first ten and the last four talk to the QMP socket named by $QMP.
Key names are QEMU's QKeyCodes (a, 1, ret, spc, ctrl, alt, meta_l, f1 and so on).
"""

import json
import os
import socket
import struct
import sys
import tempfile
import time
import zlib

# QEMU scales absolute pointer positions to 0 to 0x7fff.
ABS_MAX = 0x7FFF

# Characters `type` sends with shift held, and the key that makes each.
SHIFTED = {
    "!": "1", "@": "2", "#": "3", "$": "4", "%": "5", "^": "6", "&": "7",
    "*": "8", "(": "9", ")": "0", "_": "minus", "+": "equal", "{": "bracket_left",
    "}": "bracket_right", "|": "backslash", ":": "semicolon", '"': "apostrophe",
    "<": "comma", ">": "dot", "?": "slash", "~": "grave_accent",
}
PLAIN = {
    " ": "spc", "\n": "ret", "\t": "tab", "-": "minus", "=": "equal",
    "[": "bracket_left", "]": "bracket_right", "\\": "backslash", ";": "semicolon",
    "'": "apostrophe", ",": "comma", ".": "dot", "/": "slash", "`": "grave_accent",
}


class Qmp:
    def __init__(self, path):
        self.sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.sock.connect(path)
        self.file = self.sock.makefile("rwb")
        self.read()  # the greeting
        self.run("qmp_capabilities")

    def read(self):
        line = self.file.readline()
        if not line:
            raise SystemExit("qmp: QEMU closed the socket")
        return json.loads(line)

    def run(self, command, **arguments):
        message = {"execute": command}
        if arguments:
            message["arguments"] = arguments
        self.file.write(json.dumps(message).encode() + b"\n")
        self.file.flush()
        while True:
            reply = self.read()
            if "event" in reply:
                continue
            if "error" in reply:
                raise SystemExit(f"qmp: {command}: {reply['error'].get('desc', reply['error'])}")
            return reply.get("return")


def keys(qmp, chords):
    for chord in chords:
        names = chord.split("-")
        qmp.run("send-key", keys=[{"type": "qcode", "data": n} for n in names])
        time.sleep(0.05)


def hold(qmp, names, down):
    for name in names:
        event = {"type": "key", "data": {"down": down, "key": {"type": "qcode", "data": name}}}
        qmp.run("input-send-event", events=[event])
        time.sleep(0.05)


def type_text(qmp, text):
    chords = []
    for c in text:
        if c.isascii() and (c.islower() or c.isdigit()):
            chords.append(c)
        elif c.isascii() and c.isupper():
            chords.append("shift-" + c.lower())
        elif c in PLAIN:
            chords.append(PLAIN[c])
        elif c in SHIFTED:
            chords.append("shift-" + SHIFTED[c])
        else:
            raise SystemExit(f"qmp: cannot type {c!r}")
    keys(qmp, chords)


def screendump(qmp, path):
    path = os.path.abspath(path)
    qmp.run("screendump", filename=path, format="png")
    # QEMU writes the file before it replies; wait for a complete PNG anyway.
    for _ in range(50):
        if os.path.exists(path) and os.path.getsize(path) > 0:
            return
        time.sleep(0.1)
    raise SystemExit(f"qmp: screendump wrote nothing to {path}")


def screen_size(qmp):
    with tempfile.TemporaryDirectory() as tmp:
        shot = os.path.join(tmp, "size.png")
        screendump(qmp, shot)
        return png_size(shot)


def point(qmp, size, x, y):
    width, height = size
    events = [
        {"type": "abs", "data": {"axis": "x", "value": x * ABS_MAX // max(width - 1, 1)}},
        {"type": "abs", "data": {"axis": "y", "value": y * ABS_MAX // max(height - 1, 1)}},
    ]
    qmp.run("input-send-event", events=events)


def nudge(qmp, dx, dy):
    events = [
        {"type": "rel", "data": {"axis": "x", "value": dx}},
        {"type": "rel", "data": {"axis": "y", "value": dy}},
    ]
    qmp.run("input-send-event", events=events)


def button(qmp, down, which="left"):
    time.sleep(0.05)
    qmp.run("input-send-event", events=[{"type": "btn", "data": {"down": down, "button": which}}])


def click(qmp, x, y, which="left"):
    point(qmp, screen_size(qmp), x, y)
    button(qmp, True, which)
    button(qmp, False, which)


def drag(qmp, x, y, to_x, to_y, steps=10):
    size = screen_size(qmp)
    point(qmp, size, x, y)
    button(qmp, True)
    # libinput may hold a press back a moment; on a slow machine it would
    # count where the pointer is by then.
    time.sleep(0.1)
    for i in range(1, steps + 1):
        time.sleep(0.03)
        point(qmp, size, x + (to_x - x) * i // steps, y + (to_y - y) * i // steps)
    button(qmp, False)


def carry(qmp, x, y, to_x, to_y):
    """A drag that programs answer (Wayland's drag and drop), at a person's
    pace: what it leaves is asked for it, and what it lies over says it takes
    it, before the button is let go. A slow machine needs the time."""
    size = screen_size(qmp)
    point(qmp, size, x, y)
    button(qmp, True)
    time.sleep(0.5)
    for i in (1, 2):
        point(qmp, size, x + (to_x - x) * i // 4, y + (to_y - y) * i // 4)
        time.sleep(0.1)
    time.sleep(1.5)
    for i in (3, 4):
        point(qmp, size, x + (to_x - x) * i // 4, y + (to_y - y) * i // 4)
        time.sleep(0.1)
    time.sleep(1.5)
    button(qmp, False)


def png_size(path):
    with open(path, "rb") as f:
        head = f.read(24)
    if head[:8] != b"\x89PNG\r\n\x1a\n" or head[12:16] != b"IHDR":
        raise SystemExit(f"{path}: not a PNG")
    return struct.unpack(">II", head[16:24])


def read_png(path):
    """Returns width, height and rows of (r, g, b) tuples for an 8-bit RGB
    or RGBA PNG without interlacing, which is what QEMU writes."""
    with open(path, "rb") as f:
        data = f.read()
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        raise SystemExit(f"{path}: not a PNG")
    pos, idat, header = 8, b"", None
    while pos < len(data):
        length, kind = struct.unpack(">I4s", data[pos:pos + 8])
        body = data[pos + 8:pos + 8 + length]
        pos += 12 + length
        if kind == b"IHDR":
            header = struct.unpack(">IIBBBBB", body)
        elif kind == b"IDAT":
            idat += body
        elif kind == b"IEND":
            break
    width, height, depth, colour, _, _, interlace = header
    if depth != 8 or colour not in (2, 6) or interlace:
        raise SystemExit(f"{path}: only 8-bit RGB or RGBA PNGs without interlacing")
    bpp = 3 if colour == 2 else 4
    raw = zlib.decompress(idat)
    stride = width * bpp
    rows, prev = [], bytearray(stride)
    for y in range(height):
        start = y * (stride + 1)
        kind, line = raw[start], bytearray(raw[start + 1:start + 1 + stride])
        for i in range(stride):
            a = line[i - bpp] if i >= bpp else 0
            b = prev[i]
            c = prev[i - bpp] if i >= bpp else 0
            if kind == 1:
                line[i] = (line[i] + a) & 0xFF
            elif kind == 2:
                line[i] = (line[i] + b) & 0xFF
            elif kind == 3:
                line[i] = (line[i] + (a + b) // 2) & 0xFF
            elif kind == 4:
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                pred = a if pa <= pb and pa <= pc else (b if pb <= pc else c)
                line[i] = (line[i] + pred) & 0xFF
        rows.append([tuple(line[x * bpp:x * bpp + 3]) for x in range(width)])
        prev = line
    return width, height, rows


def hex_colour(rgb):
    return "%02x%02x%02x" % rgb


def glyph(rows, x0, y0, w, h):
    """The light mark in a box, its width against its height and its shape
    on a grid of 12 by 16, or None when the box holds no mark."""
    light = [[min(rows[y][x]) for x in range(x0, x0 + w)] for y in range(y0, y0 + h)]
    low, high = min(map(min, light)), max(map(max, light))
    if high - low < 60:
        return None
    ink = [[(v - low) / (high - low) for v in row] for row in light]
    ys = [y for y in range(h) if max(ink[y]) > 0.5]
    xs = [x for x in range(w) if max(row[x] for row in ink) > 0.5]
    top, left, tall, wide = ys[0], xs[0], ys[-1] - ys[0] + 1, xs[-1] - xs[0] + 1
    # A tall mark's own width, so a 1 stays narrow on the grid.
    middle, across = left + wide / 2, tall * 0.75

    def at(x, y):
        x, y = max(0.0, min(w - 1.0, x)), max(0.0, min(h - 1.0, y))
        i, j = min(int(x), w - 2), min(int(y), h - 2)
        a, b = x - i, y - j
        return ((ink[j][i] * (1 - a) + ink[j][i + 1] * a) * (1 - b)
                + (ink[j + 1][i] * (1 - a) + ink[j + 1][i + 1] * a) * b)

    return [at(middle + ((c + 0.5) / 12 - 0.5) * across - 0.5, top + (r + 0.5) / 16 * tall - 0.5)
            for r in range(16) for c in range(12)]


def number(path):
    """The number the question before an install shows (M8.114), read as a
    person reads it, off the screen: each digit is the key of the screen's own
    keypad it looks most like. Prints none where no question shows."""
    width, height, rows = read_png(path)
    # crates/shell-ui/src/ask.rs, layout(), on a screen it fits whole.
    card_x, card_y = round((width - 780) / 2), round((height - 500) / 2)
    if card_x < 16 or card_y < 16:
        raise SystemExit(f"{path}: {width}x{height} is too small to read the number on")
    keys = {}
    for digit in range(10):
        column, row = (1, 3) if digit == 0 else ((digit - 1) % 3, (digit - 1) // 3)
        keys[digit] = glyph(rows, card_x + 536 + column * 72 + 14, card_y + 168 + row * 52 + 7, 36, 30)
    shown = [glyph(rows, card_x + 576 + i * 32, card_y + 56, 32, 46) for i in range(4)]
    if None in keys.values() or None in shown:
        return "none"
    read = ""
    for mark in shown:
        far = sorted((sum((a - b) ** 2 for a, b in zip(mark, key)), digit) for digit, key in keys.items())
        if far[0][0] * 1.5 > far[1][0]:
            return "none"
        read += str(far[0][1])
    return read


def main(argv):
    if len(argv) < 2:
        raise SystemExit(__doc__)
    command, args = argv[1], argv[2:]
    if command == "number":
        print(number(args[0]))
        return
    if command in ("pixel", "size", "uniform", "find", "findlast", "where"):
        width, height, rows = read_png(args[0])
        if command == "size":
            print(width, height)
        elif command == "pixel":
            x, y = int(args[1]), int(args[2])
            if not (0 <= x < width and 0 <= y < height):
                raise SystemExit(f"{args[0]}: {x}, {y} is outside {width}x{height}")
            print(hex_colour(rows[y][x]))
        elif command == "find":
            x, y0, y1 = int(args[1]), int(args[2]), int(args[3])
            want = tuple(int(args[4][i:i + 2], 16) for i in (0, 2, 4))
            found = next(
                (y for y in range(max(y0, 0), min(y1, height))
                 if all(abs(a - b) <= 24 for a, b in zip(rows[y][x], want))),
                None,
            )
            print("none" if found is None else found)
        elif command == "findlast":
            y, x0, x1 = int(args[1]), int(args[2]), int(args[3])
            want = tuple(int(args[4][i:i + 2], 16) for i in (0, 2, 4))
            found = next(
                (x for x in range(min(x1, width) - 1, max(x0, 0) - 1, -1)
                 if all(abs(a - b) <= 24 for a, b in zip(rows[y][x], want))),
                None,
            )
            print("none" if found is None else found)
        elif command == "where":
            x0, y0, w, h = map(int, args[1:5])
            want = tuple(int(args[5][i:i + 2], 16) for i in (0, 2, 4))
            hits = [
                (x, y)
                for y in range(max(y0, 0), min(y0 + h, height))
                for x in range(max(x0, 0), min(x0 + w, width))
                if all(abs(a - b) <= 24 for a, b in zip(rows[y][x], want))
            ]
            if hits:
                n = len(hits)
                print(sum(x for x, _ in hits) // n, sum(y for _, y in hits) // n, n)
            else:
                print("none")
        else:
            x, y, w, h = map(int, args[1:5]) if len(args) >= 5 else (0, 0, width, height)
            colours = {p for row in rows[y:y + h] for p in row[x:x + w]}
            print("uniform " + hex_colour(colours.pop()) if len(colours) == 1 else "varied")
        return
    qmp = Qmp(os.environ["QMP"])
    if command == "screendump":
        screendump(qmp, args[0])
    elif command == "move":
        point(qmp, screen_size(qmp), int(args[0]), int(args[1]))
    elif command == "nudge":
        nudge(qmp, int(args[0]), int(args[1]))
    elif command == "click":
        click(qmp, int(args[0]), int(args[1]))
    elif command == "press":
        # The left button held down at X Y, until "release" (M8.49).
        point(qmp, screen_size(qmp), int(args[0]), int(args[1]))
        button(qmp, True)
    elif command == "release":
        button(qmp, False)
    elif command == "rightclick":
        click(qmp, int(args[0]), int(args[1]), "right")
    elif command == "drag":
        drag(qmp, *map(int, args[:4]))
    elif command == "carry":
        carry(qmp, *map(int, args[:4]))
    elif command == "key":
        keys(qmp, args)
    elif command in ("down", "up"):
        hold(qmp, args, command == "down")
    elif command == "type":
        type_text(qmp, args[0].replace("\\n", "\n"))
    elif command == "status":
        print(qmp.run("query-status")["status"])
    elif command == "wakeup":
        qmp.run("system_wakeup")
    elif command == "plug":
        # A USB stick plugged in while the VM runs (M6.6b): the raw image
        # FILE as a removable usb-storage device named ID on the xhci bus.
        name, path = args[0], args[1]
        qmp.run("blockdev-add", driver="raw", **{"node-name": name},
                file={"driver": "file", "filename": path})
        qmp.run("device_add", driver="usb-storage", bus="xhci.0", drive=name, id=name,
                removable=True)
    elif command == "unplug":
        qmp.run("device_del", id=args[0])
    elif command == "memory":
        # The driver reports only while QEMU polls it; asking again for
        # the same interval changes nothing.
        balloon = "/machine/peripheral/balloon0"
        qmp.run("qom-set", path=balloon, property="guest-stats-polling-interval", value=2)
        report = qmp.run("qom-get", path=balloon, property="guest-stats")
        stats = report.get("stats", {})
        total, available = stats.get("stat-total-memory", -1), stats.get("stat-available-memory", -1)
        if report.get("last-update", 0) == 0 or total < 0 or available < 0:
            print("none")
        else:
            print((total - available) >> 20, total >> 20)
    else:
        raise SystemExit(f"qmp: unknown command {command}\n{__doc__}")


if __name__ == "__main__":
    main(sys.argv)
