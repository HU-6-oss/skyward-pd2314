#!/usr/bin/env python3
"""Read and write the newc cpio archives Android ramdisks are made of.

Entries keep their mode, owners, times and device numbers, so a ramdisk
unpacked and packed again unpacks to the same tree.
"""
import struct

MAGIC = (b"070701", b"070702")
S_IFMT = 0o170000
S_IFDIR = 0o040000
S_IFREG = 0o100000
S_IFLNK = 0o120000
LINK_MODE = 0o755


class Entry:
    __slots__ = ("name", "mode", "uid", "gid", "nlink", "mtime", "dev", "rdev", "data")

    def __init__(self, name, mode, uid=0, gid=0, nlink=1, mtime=0, dev=(0, 0), rdev=(0, 0), data=b""):
        self.name, self.mode, self.uid, self.gid = name, mode, uid, gid
        self.nlink, self.mtime, self.dev, self.rdev, self.data = nlink, mtime, dev, rdev, data

    @property
    def is_dir(self):
        return self.mode & S_IFMT == S_IFDIR

    @property
    def is_link(self):
        return self.mode & S_IFMT == S_IFLNK

    def __repr__(self):
        return f"<Entry {self.name} {self.mode:06o} {len(self.data)}>"


def parse(archive):
    entries = []
    o = 0
    while True:
        if archive[o:o + 6] not in MAGIC:
            raise SystemExit(f"not a newc archive at {o}: {archive[o:o + 8]!r}")
        f = [int(archive[o + 6 + i * 8:o + 6 + i * 8 + 8], 16) for i in range(13)]
        ino, mode, uid, gid, nlink, mtime, size = f[0:7]
        dev = (f[7], f[8])
        rdev = (f[9], f[10])
        namesize = f[11]
        name = archive[o + 110:o + 110 + namesize - 1].decode("utf-8", "surrogateescape")
        body = o + ((110 + namesize + 3) // 4 * 4)
        data = archive[body:body + size]
        o = body + ((size + 3) // 4 * 4)
        if name == "TRAILER!!!":
            break
        entries.append(Entry(name, mode, uid, gid, nlink, mtime, dev, rdev, data))
    return entries


def encode(entries):
    out = bytearray()
    for index, e in enumerate(entries):
        name = e.name.encode("utf-8", "surrogateescape")
        fields = (300000 + index, e.mode, e.uid, e.gid, e.nlink, e.mtime, len(e.data),
                  e.dev[0], e.dev[1], e.rdev[0], e.rdev[1], len(name) + 1, 0)
        out += b"070701" + b"".join(b"%08x" % (v & 0xFFFFFFFF) for v in fields)
        out += name + b"\0"
        out += b"\0" * (-len(out) % 4)
        out += e.data
        out += b"\0" * (-len(out) % 4)
    trailer = b"TRAILER!!!"
    fields = (0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, len(trailer) + 1, 0)
    out += b"070701" + b"".join(b"%08x" % v for v in fields)
    out += trailer + b"\0"
    out += b"\0" * (-len(out) % 4)
    return bytes(out)


class Ramdisk:
    def __init__(self, entries):
        self.entries = entries

    @classmethod
    def decode(cls, cpio):
        return cls(parse(cpio))

    def find(self, name):
        for e in self.entries:
            if e.name == name:
                return e
        return None

    def replace(self, name, data):
        e = self.find(name)
        if e is None:
            raise SystemExit(f"{name} is not in the ramdisk")
        if e.mode & S_IFMT != S_IFREG:
            raise SystemExit(f"{name} is not a regular file")
        e.data = data

    def insert(self, name, mode, data):
        if self.find(name) is not None:
            raise SystemExit(f"{name} is already in the ramdisk")
        parts = name.split("/")
        parent = ""
        for part in parts[:-1]:
            parent = f"{parent}/{part}" if parent else part
            e = self.find(parent)
            if e is None:
                self.entries.append(Entry(parent, S_IFDIR | 0o755, nlink=2))
            elif not e.is_dir:
                raise SystemExit(f"{parent} is not a directory")
        self.entries.append(Entry(name, mode, data=data))

    def add(self, name, mode, data):
        self.insert(name, S_IFREG | mode, data)

    def link(self, name, target):
        e = self.find(name)
        if e is not None:
            if not e.is_link:
                raise SystemExit(f"{name} is in the ramdisk and is not a link")
            e.data = target.encode()
        else:
            self.insert(name, S_IFLNK | LINK_MODE, target.encode())

    def encode(self):
        return encode(self.entries)
