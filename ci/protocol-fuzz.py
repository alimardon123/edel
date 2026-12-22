#!/usr/bin/env python3
"""Sends a running compositor random but mostly well-formed Wayland
requests from many short-lived clients, and fails when the compositor
stops answering (roadmap M8.97), with the Python standard library only.

    protocol-fuzz.py SEEDS [CONNECTIONS [REQUESTS]]

SEEDS is a number or FIRST-LAST; each seed runs CONNECTIONS clients (5 by
default), one after the other, of up to REQUESTS requests each (400). The
same seed sends the same requests, so a failure names the seed to run
again. WAYLAND_DISPLAY and XDG_RUNTIME_DIR name the compositor.

Each client binds globals, often maps a window or two first so the
requests reach window management, then picks a live object and one of its
requests and fills the arguments from the protocol's XML: enum values,
serials the compositor sent, objects of the right interface, sizes and
strings from a list of the usual and the odd. A protocol error ends that
client only, as it should; the compositor must still answer a new client's
wl_display.sync within 5 s after every seed, or the run stops, prints the
seed and the last requests sent, and fails.

The XML is read from the crates the compositor is built with, at the
versions in Cargo.lock, in Cargo's registry (CARGO_HOME, else ~/.cargo):
the requests are the ones our compositor's protocol code knows.

Inspired by how other desktops test themselves (the review of
2026-12-18): niri runs random sequences of layout operations and checks
its rules after each; this runs random sequences of whole requests and
checks the one rule every request must keep, that no client stops the
desktop. Found on 2026-12-21: wl_shm_pool.resize(0), a wl_subsurface
placed above itself and a screencopy of a negative area each ended the
compositor, and a popup made its own parent froze it (`guards.rs`).

Kept away from sizes below zero in wl_region, wl_surface.damage,
xdg_positioner and zwlr_layer_surface_v1: smithay 0.7 only asserts those
in debug builds, which the test runs, and they cost nothing in a release
build.
"""
import array
import glob
import os
import random
import re
import socket
import struct
import sys
import time
import xml.etree.ElementTree as ET


def protocol_files():
    """The XML of the crates in Cargo.lock, from Cargo's registry."""
    lock = open(os.path.join(os.path.dirname(__file__), '..', 'Cargo.lock')).read()
    home = os.environ.get('CARGO_HOME') or os.path.expanduser('~/.cargo')
    files = []
    for crate in ('wayland-server', 'wayland-protocols', 'wayland-protocols-wlr',
                  'wayland-protocols-misc', 'wayland-protocols-plasma'):
        found = re.search(r'name = "%s"\nversion = "([^"]+)"' % re.escape(crate), lock)
        if not found:
            continue
        for root in glob.glob(os.path.join(home, 'registry', 'src', '*', '%s-%s' % (crate, found.group(1)))):
            mine = sorted(glob.glob(os.path.join(root, '**', '*.xml'), recursive=True),
                          key=lambda p: ('/stable/' not in p, '/staging/' not in p, p))
            files += mine
    if not files:
        sys.exit('protocol-fuzz: no protocol XML in Cargo\'s registry; build the compositor first')
    return files


def read_interfaces(files):
    """Each interface's version, requests, events and enums; the first
    file that names an interface wins, stable before staging before
    unstable."""
    interfaces = {}
    for path in files:
        try:
            root = ET.parse(path).getroot()
        except ET.ParseError:
            continue
        for node in root.findall('interface'):
            name = node.get('name')
            if name in interfaces:
                continue
            enums = {}
            for enum in node.findall('enum'):
                values = [int(entry.get('value'), 0) for entry in enum.findall('entry')]
                enums[enum.get('name')] = (values, enum.get('bitfield') == 'true')

            def messages(tag):
                out = []
                for message in node.findall(tag):
                    args = [(a.get('name'), a.get('type'), a.get('interface'), a.get('enum'),
                             a.get('allow-null') == 'true') for a in message.findall('arg')]
                    out.append((message.get('name'), args, message.get('type') == 'destructor',
                                int(message.get('since', '1'))))
                return out
            interfaces[name] = dict(version=int(node.get('version')), requests=messages('request'),
                                    events=messages('event'), enums=enums)
    return interfaces


IFACES = {}
ODD_NUMBERS = [0, 1, 2, 3, 4, 5, 7, 16, 64, 100, 256, 1023, 4096, 32767, 65535,
               0x7fffffff, 0x80000000, 0xfffffffe, 0xffffffff]
ODD_STRINGS = ['', 'a', 'edel-test', 'org.edel.Fuzz', 'x' * 300, '\u00e9t\u00e9', 'text/plain',
               'text/plain;charset=utf-8', '/', '../..']
# Sizes below zero that only smithay's debug assertions mind (see above).
DEBUG_ONLY = (('wl_region', 'wl_surface', 'xdg_positioner', 'zwlr_layer_surface_v1'),
              ('width', 'height', 'parent_width', 'parent_height'))


def pad(data):
    return data + b'\0' * ((-len(data)) % 4)


def string(text):
    data = text.encode() + b'\0'
    return struct.pack('<I', len(data)) + pad(data)


def memfd(size):
    fd = os.memfd_create('edel-fuzz')
    os.ftruncate(fd, max(size, 0))
    return fd


class Client:
    """One connection: its objects by id, the serials it was sent, and
    whether the compositor ended it with an error."""

    def __init__(self, rnd):
        self.rnd = rnd
        path = os.path.join(os.environ['XDG_RUNTIME_DIR'], os.environ.get('WAYLAND_DISPLAY', 'wayland-0'))
        self.sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.sock.connect(path)
        self.sock.setblocking(False)
        self.objects = {1: ('wl_display', 1)}
        self.next_id = 2
        self.buffer = b''
        self.globals = []
        self.serials = [0, 1]
        self.dead = False
        self.error = None
        self.syncs = {}
        self.sent = []
        self.registry = self.new('wl_registry', 1)
        self.send(1, 1, struct.pack('<I', self.registry))

    def new(self, interface, version):
        oid = self.next_id
        self.next_id += 1
        self.objects[oid] = (interface, version)
        return oid

    def send(self, oid, opcode, payload, fds=()):
        message = struct.pack('<II', oid, ((8 + len(payload)) << 16) | opcode) + payload
        try:
            if fds:
                self.sock.sendmsg([message], [(socket.SOL_SOCKET, socket.SCM_RIGHTS, array.array('i', fds))])
            else:
                self.sock.sendall(message)
        except (BlockingIOError, BrokenPipeError, ConnectionResetError):
            self.dead = True

    def pump(self, wait=0.0):
        end = time.time() + wait
        while True:
            try:
                data, ancillary, _, _ = self.sock.recvmsg(65536, socket.CMSG_SPACE(28 * 4))
            except BlockingIOError:
                if time.time() >= end:
                    break
                time.sleep(0.005)
                continue
            except OSError:
                self.dead = True
                return
            for _, kind, fds in ancillary:
                if kind == socket.SCM_RIGHTS:
                    got = array.array('i')
                    got.frombytes(fds[:len(fds) - len(fds) % 4])
                    for fd in got:
                        os.close(fd)
            if not data:
                self.dead = True
                return
            self.buffer += data
            self.parse()
        self.parse()

    def parse(self):
        while len(self.buffer) >= 8:
            oid, word = struct.unpack_from('<II', self.buffer)
            size, opcode = word >> 16, word & 0xffff
            if size < 8 or len(self.buffer) < size:
                return
            body, self.buffer = self.buffer[8:size], self.buffer[size:]
            if oid == 1 and opcode == 0:
                obj, code, length = struct.unpack_from('<III', body)
                self.error = (self.objects.get(obj, ('?',))[0], code, body[12:12 + length - 1].decode(errors='replace'))
            elif oid == 1 and opcode == 1:
                self.objects.pop(struct.unpack_from('<I', body)[0], None)
            elif oid in self.syncs:
                self.syncs[oid] = True
            elif oid == self.registry and opcode == 0:
                name, length = struct.unpack_from('<II', body)
                interface = body[8:8 + length - 1].decode()
                version, = struct.unpack_from('<I', body, 8 + ((length + 3) & ~3))
                self.globals.append((name, interface, version))
            elif oid in self.objects:
                events = IFACES.get(self.objects[oid][0], {}).get('events', [])
                if opcode < len(events):
                    self.remember_serials(events[opcode][1], body)

    def remember_serials(self, args, body):
        offset = 0
        try:
            for name, kind, _, _, _ in args:
                if kind in ('string', 'array'):
                    length, = struct.unpack_from('<I', body, offset)
                    offset += 4 + ((length + 3) & ~3)
                elif kind != 'fd':
                    value, = struct.unpack_from('<I', body, offset)
                    offset += 4
                    if name == 'serial' and value not in self.serials:
                        self.serials = (self.serials + [value])[-20:]
        except struct.error:
            pass

    def sync(self, timeout):
        callback = self.new('wl_callback', 1)
        self.syncs[callback] = False
        self.send(1, 0, struct.pack('<I', callback))
        end = time.time() + timeout
        while time.time() < end and not self.syncs[callback] and not self.dead:
            self.pump(0.02)
        return self.syncs[callback]

    def bind(self, interface):
        for name, offered, version in self.globals:
            if offered == interface and interface in IFACES:
                version = min(version, IFACES[interface]['version'])
                oid = self.new(interface, version)
                self.send(self.registry, 0, struct.pack('<I', name) + string(interface) + struct.pack('<II', version, oid))
                return oid
        raise LookupError(interface)

    def request(self, oid, name, *values, fds=()):
        """A request by name, its arguments in order (fds aside)."""
        interface, version = self.objects[oid]
        requests = IFACES[interface]['requests']
        opcode = next(i for i, r in enumerate(requests) if r[0] == name)
        payload, created, values = b'', None, list(values)
        for _, kind, of, _, _ in requests[opcode][1]:
            if kind == 'fd':
                continue
            value = values.pop(0)
            if kind == 'new_id':
                created = of
                payload += struct.pack('<I', self.next_id)
            elif kind == 'string':
                payload += string(value)
            else:
                payload += struct.pack('<I', value & 0xffffffff)
        made = self.new(created, version) if created else None
        self.send(oid, opcode, payload, fds)
        self.sent.append('%s@%d.%s' % (interface, oid, name))
        return made

    def window(self, width=200, height=150, parent=None):
        """A mapped xdg_toplevel with a buffer of its own."""
        compositor, shm, wm = self.bind('wl_compositor'), self.bind('wl_shm'), self.bind('xdg_wm_base')
        fd = memfd(width * height * 4)
        pool = self.request(shm, 'create_pool', 0, width * height * 4, fds=[fd])
        os.close(fd)
        buffer = self.request(pool, 'create_buffer', 0, 0, width, height, width * 4, 1)
        surface = self.request(compositor, 'create_surface', 0)
        xdg = self.request(wm, 'get_xdg_surface', 0, surface)
        toplevel = self.request(xdg, 'get_toplevel', 0)
        self.request(toplevel, 'set_title', 'fuzz')
        self.request(toplevel, 'set_app_id', 'org.edel.Fuzz')
        if parent:
            self.request(toplevel, 'set_parent', parent)
        self.request(surface, 'commit')
        self.sync(2)
        self.request(xdg, 'ack_configure', self.serials[-1])
        self.request(surface, 'attach', buffer, 0, 0)
        self.request(surface, 'commit')
        self.sync(2)
        return toplevel

    def number(self, interface, request, name, kind, enum, pool_size):
        rnd = self.rnd
        if enum and rnd.random() < 0.85:
            if '.' in enum:
                interface, enum = enum.split('.', 1)
            values, bitfield = IFACES.get(interface, {}).get('enums', {}).get(enum, ([0], False))
            if bitfield:
                return sum(v for v in set(values) if rnd.random() < 0.4)
            return rnd.choice(values or [0])
        if name == 'serial' and rnd.random() < 0.9:
            value = rnd.choice(self.serials)
        elif name in ('width', 'height', 'x', 'y') and rnd.random() < 0.8:
            value = rnd.choice([0, 1, 10, 64, 200, 400, 800, 1280, 5000]) if rnd.random() < 0.85 else rnd.randrange(-100, 100)
        elif name == 'stride' and rnd.random() < 0.8:
            value = rnd.choice([4, 40, 256, 800, 1600, 3200])
        elif name == 'size' and request in ('create_pool', 'resize'):
            value = pool_size if rnd.random() < 0.9 else rnd.choice(ODD_NUMBERS)
        elif name == 'offset' and rnd.random() < 0.8:
            value = 0
        elif name == 'format' and rnd.random() < 0.8:
            value = rnd.choice([0, 1])
        else:
            value = rnd.choice(ODD_NUMBERS) if rnd.random() < 0.7 else rnd.getrandbits(32)
        if kind == 'fixed' and rnd.random() < 0.7:
            value = rnd.randrange(-2000, 2000) * 256
        value &= 0xffffffff
        if interface in DEBUG_ONLY[0] and name in DEBUG_ONLY[1] and value & 0x80000000:
            value = 1
        return value

    def random_request(self):
        rnd = self.rnd
        if self.globals and (rnd.random() < 0.08 or len(self.objects) < 6):
            name, interface, version = rnd.choice(self.globals)
            if interface in IFACES:
                self.bind(interface)
            return
        oid = rnd.choice(list(self.objects))
        interface, version = self.objects[oid]
        if interface not in IFACES or interface == 'wl_registry':
            return
        choices = [(i, r) for i, r in enumerate(IFACES[interface]['requests']) if r[3] <= version or rnd.random() < 0.002]
        if not choices:
            return
        opcode, (name, args, destructor, _) = rnd.choice(choices)
        if destructor and rnd.random() < 0.6:
            return
        pool_size = rnd.choice([4096, 65536, 1 << 20, 16, 0])
        payload, fds, created = b'', [], None
        for arg, kind, of, enum, nullable in args:
            if kind in ('int', 'uint', 'fixed'):
                payload += struct.pack('<I', self.number(interface, name, arg, kind, enum, pool_size))
            elif kind == 'object':
                live = [i for i, (n, _) in self.objects.items() if of is None or n == of]
                if nullable and (rnd.random() < 0.15 or not live):
                    value = 0
                elif not live:
                    for fd in fds:
                        os.close(fd)
                    return
                elif rnd.random() < 0.995:
                    value = rnd.choice(live)
                else:
                    value = rnd.choice([0, 1, self.next_id + 5, rnd.randrange(1, self.next_id + 1)])
                payload += struct.pack('<I', value)
            elif kind == 'new_id':
                created = of
                payload += struct.pack('<I', self.next_id)
            elif kind == 'string':
                if nullable and rnd.random() < 0.2:
                    payload += struct.pack('<I', 0)
                else:
                    data = rnd.choice(ODD_STRINGS).encode() + b'\0'
                    if rnd.random() < 0.03:
                        data = data[:-1] + b'\xff\xfe\0'
                    payload += struct.pack('<I', len(data)) + pad(data)
            elif kind == 'array':
                length = rnd.choice([0, 4, 8, 12, 64])
                payload += struct.pack('<I', length) + bytes(rnd.getrandbits(8) for _ in range(length))
            elif kind == 'fd':
                fds.append(memfd(pool_size) if rnd.random() < 0.9 else os.open('/dev/null', os.O_RDWR))
        if created:
            self.new(created, version)
        self.send(oid, opcode, payload, fds)
        for fd in fds:
            os.close(fd)
        if destructor:
            self.objects.pop(oid, None)
        self.sent.append('%s@%d.%s' % (interface, oid, name))


def answers(timeout=5):
    """Whether a new client gets wl_display.sync answered in time."""
    try:
        client = Client(random.Random(0))
    except OSError:
        return False
    alive = client.sync(timeout)
    client.sock.close()
    return alive


def run_seed(seed, connections, requests):
    errors = []
    for k in range(connections):
        rnd = random.Random(seed * 100000 + k)
        client = Client(rnd)
        client.sync(2)
        if rnd.random() < 0.7:
            try:
                first = client.window()
                if rnd.random() < 0.4:
                    client.window(120, 90, parent=first)
            except (LookupError, StopIteration, IndexError):
                pass
        for _ in range(requests):
            if client.dead or client.error:
                break
            client.random_request()
            if rnd.random() < 0.1:
                client.pump(0)
        client.pump(0.05)
        if client.error:
            errors.append(client.error)
        # Leave in every way: a clean close, or in the middle of a message.
        if rnd.random() < 0.2:
            try:
                client.sock.send(struct.pack('<II', 1, (64 << 16))[:6])
            except OSError:
                pass
        client.sock.close()
        if not answers():
            return client.sent[-40:]
    return None


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    first, _, last = sys.argv[1].partition('-')
    first, last = int(first), int(last or first)
    connections = int(sys.argv[2]) if len(sys.argv) > 2 else 5
    requests = int(sys.argv[3]) if len(sys.argv) > 3 else 400
    IFACES.update(read_interfaces(protocol_files()))
    started = time.time()
    for seed in range(first, last + 1):
        lost = run_seed(seed, connections, requests)
        if lost is not None:
            print('FAIL: the compositor stopped answering after seed %d; its last requests:\n  %s'
                  % (seed, '\n  '.join(lost)))
            sys.exit(1)
    print('protocol-fuzz: seeds %d to %d, %d clients each, answered after every one (%.0f s)'
          % (first, last, connections, time.time() - started))


if __name__ == '__main__':
    main()
