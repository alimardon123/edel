#!/usr/bin/env python3
"""Cuts the power at many moments of our files app's work (M10.29).

usage: sudo ci/power-cut.py TEST-PROGRAM [STATES] [FILE-SYSTEM]

Two disks are made whose every write is written down, in order, with the
moments each disk was told to keep what it had (a flush). The jobs of
crates/files are played on them (the test `jobs_for_a_power_cut`). Then, for
STATES moments of that story, both disks are made again as a cut there could
have left them: all that was flushed, and any part of what was not. Each is
opened as after a restart, and looked through:

- every file that was there at the start is whole in at least one place;
- nothing that has a name a person sees is half a file;
- a copy or a move to another disk that said it was done, is.

Needs root, loop devices and FUSE, no other program. On ext4, Btrfs and exFAT
nothing may be wrong. FAT writes the two halves of its own renames and
deletions in no order, so there a file that is renamed or deleted at the very
moment of the cut can be found broken, whichever app does it; CI plays ext4.
"""

import collections, ctypes, hashlib, os, random, shutil, struct, subprocess, sys, tempfile, threading

SIZE = 128 << 20
BLOCK = 4096
NAMES = ["one", "two"]
libc = ctypes.CDLL(None, use_errno=True)


class Disks:
    """The two disks and a file for marks, as FUSE shows them to loop devices."""

    def __init__(self, at):
        self.data = [bytearray(SIZE), bytearray(SIZE)]
        self.log = []  # (disk, offset, bytes), (disk, None, None) or ("mark", text)
        self.fd = os.open("/dev/fuse", os.O_RDWR)
        how = f"fd={self.fd},rootmode=40000,user_id=0,group_id=0,max_read=131072".encode()
        if libc.mount(b"power-cut", at.encode(), b"fuse", 0, how):
            raise OSError(ctypes.get_errno(), "mounting FUSE")
        threading.Thread(target=self.serve, daemon=True).start()

    def attr(self, node):
        size = SIZE if node in (2, 3) else 0
        mode = 0o40755 if node == 1 else 0o100600
        return struct.pack("<6Q10I", node, size, size // 512, 0, 0, 0, 0, 0, 0, mode, 1, 0, 0, 0, BLOCK, 0)

    def serve(self):
        while True:
            try:
                ask = os.read(self.fd, (1 << 20) + 65536)
            except OSError as error:
                if error.errno == 19:  # unmounted
                    return
                if error.errno in (2, 4, 11):
                    continue
                raise
            _, what, number, node = struct.unpack_from("<IIQQ", ask)
            error, out = self.answer(what, node, ask[40:])
            if error is not None:
                os.write(self.fd, struct.pack("<IiQ", 16 + len(out), -error, number) + out)

    def answer(self, what, node, body):
        if what in (2, 42):  # forget
            return None, b""
        if what == 26:  # init
            return 0, struct.pack("<4I2H2I2H8I", 7, 31, 131072, 0x20, 16, 12, 1 << 20, 1, 256, 0, *[0] * 8)
        if what == 1:  # lookup
            name = body.rstrip(b"\0").decode()
            if name not in NAMES + ["mark"]:
                return 2, b""
            node = 2 + (NAMES + ["mark"]).index(name)
            return 0, struct.pack("<4Q2I", node, 0, 3600, 3600, 0, 0) + self.attr(node)
        if what in (3, 4):  # getattr, setattr
            return 0, struct.pack("<Q2I", 3600, 0, 0) + self.attr(node)
        if what in (14, 27):  # open, past the cache: what the disk is told
            return 0, struct.pack("<Q2I", 0, 1, 0)
        if what == 15:  # read
            _, at, size = struct.unpack_from("<QQI", body)
            return 0, bytes(self.data[node - 2][at : at + size])
        if what == 16:  # write
            _, at, size = struct.unpack_from("<QQI", body)
            new = body[40 : 40 + size]
            if node == 4:
                self.log.append(("mark", new.decode().strip()))
            else:
                self.data[node - 2][at : at + size] = new
                self.log.append((node - 2, at, new))
            return 0, struct.pack("<2I", size, 0)
        if what == 20:  # fsync
            if node in (2, 3):
                self.log.append((node - 2, None, None))
            return 0, b""
        if what in (18, 25, 29, 30):  # release, flush
            return 0, b""
        return 38, b""


def run(*words, **how):
    return subprocess.run(words, check=True, capture_output=True, text=True, **how).stdout.strip()


def digest(path):
    try:
        with open(path, "rb") as file:
            return hashlib.sha256(file.read()).hexdigest()
    except OSError as error:
        return f"unreadable: {error.strerror}"


def files(top):
    """Each file by its path below `top`, and what is in it."""
    out = {}
    for at, _, names in os.walk(top):
        for name in names:
            path = os.path.join(at, name)
            if os.path.isfile(path) and not os.path.islink(path):
                out[os.path.relpath(path, top)] = digest(path)
    return out


def after_cut(before, log, cut, rng):
    """The two disks as a cut before log[cut] can have left them."""
    disks = [bytearray(data) for data in before]
    for disk in (0, 1):
        waiting = []
        for which, at, new in (one for one in log[:cut] if one[0] == disk):
            if at is not None:
                waiting.append((at, new))
                continue
            for at, new in waiting:
                disks[disk][at : at + len(new)] = new
            waiting = []
        kept = rng.choice([0, 0.1, 0.5, 0.9, 1])
        for at, new in waiting:
            for some in range(0, len(new), BLOCK):
                if rng.random() < kept:
                    part = new[some : some + BLOCK]
                    disks[disk][at + some : at + some + len(part)] = part
    return disks


def main():
    program, states = sys.argv[1], int(sys.argv[2]) if len(sys.argv) > 2 else 300
    kind = sys.argv[3] if len(sys.argv) > 3 else "ext4"
    options = {"ext4": "commit=1", "vfat": "iocharset=utf8"}.get(kind, "rw")
    work = tempfile.mkdtemp(prefix="power-cut-", dir="/dev/shm")
    fuse, loops = os.path.join(work, "fuse"), []
    os.mkdir(fuse)
    tops = [os.path.join(work, name) for name in NAMES]
    disks = Disks(fuse)
    try:
        for name, top in zip(NAMES, tops):
            os.mkdir(top)
            image = os.path.join(fuse, name)
            quiet = ["-q", "-E", "nodiscard,lazy_itable_init=0,lazy_journal_init=0"] if kind == "ext4" else []
            loops.append(run("losetup", "--find", "--show", image))
            run(f"mkfs.{kind}", *quiet, loops[-1])
            run("mount", "-t", kind, "-o", options, loops[-1], top)
        mark = os.path.join(fuse, "mark")
        play = dict(os.environ, EDEL_TEST_DISKS=":".join(tops), EDEL_TEST_CUT=mark)
        done = subprocess.run(
            [program, "--ignored", "--exact", "jobs::tests::jobs_for_a_power_cut", "--nocapture"],
            env=play, capture_output=True, text=True)
        if done.returncode or "1 passed" not in done.stdout:
            sys.exit(f"the jobs did not play:\n{done.stdout}{done.stderr}")
        log = list(disks.log)
        last = [files(top) for top in tops]
    finally:
        for top in tops:
            subprocess.run(["umount", top], capture_output=True)
        for loop in loops:
            subprocess.run(["losetup", "-d", loop], capture_output=True)
        subprocess.run(["umount", fuse], capture_output=True)

    start = next(n for n, one in enumerate(log) if one == ("mark", "start"))
    marks = [(n, one[1]) for n, one in enumerate(log) if one[0] == "mark"]
    print(f"{len(log) - start} writes and flushes to cut between, {len(marks)} marks", flush=True)
    before = [bytearray(SIZE), bytearray(SIZE)]
    for disk, at, new in (one for one in log[:start] if one[0] != "mark"):
        if at is not None:
            before[disk][at : at + len(new)] = new
    story = log[start:]
    at = [(n - start, text) for n, text in marks]

    images = [os.path.join(work, name + ".img") for name in NAMES]
    first = look(before, images, tops, kind, options)
    whole = {what for disk in first + last for what in disk.values()}
    there = {what for disk in first for what in disk.values()}
    wrong, rng = [], random.Random(1)
    for number in range(states):
        # Even cuts through the whole story, each at a place of its own.
        cut = min(len(story), int((number + rng.random()) * len(story) / states) + 1)
        said = [text for n, text in at if n < cut]
        now = look(after_cut(before, story, cut, rng), images, tops, kind, options)
        have = collections.Counter(what for disk in now for what in disk.values())
        where = f"cut {cut} of {len(story)}, after {said[-1]!r}"
        wrong += [f"{where}: {path} is lost" for disk in first for path, what in disk.items() if what not in have]
        for top, disk in zip(NAMES, now):
            for path, what in disk.items():
                if what in whole or any(part.startswith(".") for part in path.split("/")):
                    continue
                wrong.append(f"{where}: {top}/{path} is half a file")
        for text in said:
            if text.startswith("done to "):
                folder = text.removeprefix("done to ")
                lost = {p: w for p, w in last[1].items() if p.startswith(folder + "/") and now[1].get(p) != w}
                wrong += [f"{where}: {path} is not there, though it was done" for path in lost]
    shutil.rmtree(work)
    for one in wrong[:40]:
        print("FAIL:", one)
    print(f"{states} cuts, {len(there)} files: {len(wrong)} things wrong")
    sys.exit(bool(wrong))


def look(disks, images, tops, kind, options):
    """What a person finds on both after the next start."""
    for data, image, top in zip(disks, images, tops):
        with open(image, "wb") as file:
            file.write(data)
        run("mount", "-t", kind, "-o", f"loop,{options}", image, top)
    found = [files(top) for top in tops]
    for top in tops:
        run("umount", top)
    return found


main()
