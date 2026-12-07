#!/usr/bin/env python3
"""Read and rebuild a vendor_boot image (header v3/v4) with a new ramdisk.

Layout, as mkbootimg lays it out:
    page 0        header
    page 1        vendor ramdisk (fragments, one after another)
    ...           dtb
    ...           vendor ramdisk table
    ...           bootconfig
then the AVB footer that fills the partition.

Usage:
    vendor_boot.py info  <stock.img>
    vendor_boot.py get   <stock.img> <fragment-index|name> <out.bin>
    vendor_boot.py repack <stock.img> --ramdisk <new.bin> --out <new.img>
                          [--partition-size 134217728] [--no-footer]
"""
import argparse
import hashlib
import struct
import sys

PAGE_DEFAULT = 4096
MAGIC = b"VNDRBOOT"
BLOCK = 4096
FRAG_TYPES = {0: "platform", 1: "recovery", 2: "dlkm"}


def align(n, unit):
    return (n + unit - 1) // unit * unit


class VendorBoot:
    def __init__(self, data):
        if data[:8] != MAGIC:
            raise SystemExit("not a vendor_boot image (magic %r)" % data[:8])
        self.data = data
        self.header = bytearray(data[:4096])
        u32 = lambda o: struct.unpack_from("<I", data, o)[0]
        self.version = u32(8)
        self.page = u32(12)
        self.kernel_addr = u32(16)
        self.ramdisk_addr = u32(20)
        self.ramdisk_size = u32(24)
        self.cmdline = data[28:28 + 2048].split(b"\0")[0].decode("utf-8", "replace")
        self.tags_addr = u32(2076)
        self.name = data[2080:2096].split(b"\0")[0].decode("utf-8", "replace")
        self.header_size = u32(2096)
        self.dtb_size = u32(2100)
        self.dtb_addr = struct.unpack_from("<Q", data, 2104)[0]
        self.table_size = u32(2112)
        self.entry_num = u32(2116)
        self.entry_size = u32(2120)
        self.bootconfig_size = u32(2124)

        self.ramdisk_off = self.page
        self.dtb_off = self.ramdisk_off + align(self.ramdisk_size, self.page)
        self.table_off = self.dtb_off + align(self.dtb_size, self.page)
        self.bootconfig_off = self.table_off + align(self.table_size, self.page)

        self.ramdisk = data[self.ramdisk_off:self.ramdisk_off + self.ramdisk_size]
        self.dtb = data[self.dtb_off:self.dtb_off + self.dtb_size]
        self.table = bytearray(data[self.table_off:self.table_off + self.table_size])
        self.bootconfig = data[self.bootconfig_off:self.bootconfig_off + self.bootconfig_size]
        self.fragments = []
        for i in range(self.entry_num):
            e = self.table_off + i * self.entry_size
            size, offset, rtype = struct.unpack_from("<III", data, e)
            name = data[e + 12:e + 44].split(b"\0")[0].decode("utf-8", "replace")
            board_id = data[e + 44:e + 76]
            self.fragments.append(dict(index=i, size=size, offset=offset, type=rtype,
                                       name=name, board_id=board_id,
                                       data=data[self.ramdisk_off + offset:self.ramdisk_off + offset + size]))

    def describe(self):
        print(f"header v{self.version}  page {self.page}  header_size {self.header_size}")
        print(f"cmdline: {self.cmdline}")
        print(f"ramdisk {self.ramdisk_size} bytes at {self.ramdisk_off}")
        print(f"dtb     {self.dtb_size} bytes at {self.dtb_off}")
        print(f"table   {self.table_size} bytes ({self.entry_num} x {self.entry_size}) at {self.table_off}")
        print(f"bootconfig {self.bootconfig_size} bytes at {self.bootconfig_off}")
        end = self.bootconfig_off + align(self.bootconfig_size, self.page)
        print(f"image content ends {end} bytes")
        for f in self.fragments:
            print(f"  [{f['index']}] {f['type']}({FRAG_TYPES.get(f['type'], '?')}) "
                  f"name={f['name']!r} size={f['size']} offset={f['offset']}")
        if self.data[-64:-60] == b"AVBf":
            ois, vbo, vbs = struct.unpack_from(">QQQ", self.data, len(self.data) - 64 + 12)
            print(f"footer: image {ois}, vbmeta at {vbo} ({vbs} bytes)")
        else:
            print("footer: none")

    def build(self, new_ramdisk):
        """The image with `new_ramdisk` in place of the single fragment."""
        if self.entry_num != 1:
            raise SystemExit("only one-fragment vendor_boot images are handled (this has %d)" % self.entry_num)
        frag = self.fragments[0]
        header = bytearray(self.header)
        struct.pack_into("<I", header, 24, len(new_ramdisk))
        # The table entry: size, offset (from the start of the ramdisk area), type.
        table = bytearray(self.table)
        struct.pack_into("<III", table, 0, len(new_ramdisk), 0, frag["type"])

        out = bytearray()
        out += header
        out += b"\0" * (align(len(header), self.page) - len(header))
        out += new_ramdisk
        out += b"\0" * (align(len(new_ramdisk), self.page) - len(new_ramdisk))
        out += self.dtb
        out += b"\0" * (align(len(self.dtb), self.page) - len(self.dtb))
        out += table
        out += b"\0" * (align(len(table), self.page) - len(table))
        out += self.bootconfig
        out += b"\0" * (align(len(self.bootconfig), self.page) - len(self.bootconfig))
        return bytes(out)


def footed(image, partition, partition_size):
    """image + unsigned vbmeta + AVB footer filling `partition_size` bytes."""
    salt = hashlib.sha256(image).digest()
    digest = hashlib.sha256(salt + image).digest()
    descriptor = bytearray()
    descriptor += struct.pack(">QQ", 2, 0)  # hash descriptor tag, length (fixed below)
    descriptor += struct.pack(">Q", len(image))
    alg = bytearray(32)
    alg[:6] = b"sha256"
    descriptor += alg
    descriptor += struct.pack(">IIII", len(partition), len(salt), len(digest), 0)
    descriptor += b"\0" * 60
    descriptor += partition.encode()
    descriptor += salt + digest
    while len(descriptor) % 8:
        descriptor += b"\0"
    struct.pack_into(">Q", descriptor, 8, len(descriptor) - 16)

    aux = align(len(descriptor), 64)
    vbmeta = bytearray()
    vbmeta += b"AVB0" + struct.pack(">II", 1, 0)
    vbmeta += struct.pack(">QQ", 0, aux)  # auth block size, aux block size
    vbmeta += struct.pack(">I", 0)       # algorithm NONE
    n = len(descriptor)
    for field in (0, 0, 0, 0, n, 0, n, 0, 0, n, 0):
        vbmeta += struct.pack(">Q", field)
    vbmeta += struct.pack(">II", 0, 0)
    vbmeta += b"skyward-pack"
    vbmeta += b"\0" * (256 - len(vbmeta))
    vbmeta += descriptor
    vbmeta += b"\0" * (aux - len(descriptor))

    offset = align(len(image), BLOCK)
    end = offset + align(len(vbmeta), BLOCK)
    if end + BLOCK > partition_size:
        raise SystemExit(f"{len(image)} bytes and its vbmeta do not fit {partition_size}")
    out = bytearray(image)
    out += b"\0" * (offset - len(out))
    out += vbmeta
    out += b"\0" * (partition_size - 64 - len(out))
    out += b"AVBf" + struct.pack(">II", 1, 0)
    out += struct.pack(">QQQ", len(image), offset, len(vbmeta))
    out += b"\0" * (partition_size - len(out))
    return bytes(out)


def main():
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest="cmd", required=True)
    p = sub.add_parser("info"); p.add_argument("image")
    p = sub.add_parser("get"); p.add_argument("image"); p.add_argument("fragment"); p.add_argument("out")
    p = sub.add_parser("repack")
    p.add_argument("image")
    p.add_argument("--ramdisk", required=True)
    p.add_argument("--out", required=True)
    p.add_argument("--partition-size", type=int, default=134217728)
    p.add_argument("--no-footer", action="store_true")
    a = ap.parse_args()

    vb = VendorBoot(open(a.image, "rb").read())
    if a.cmd == "info":
        vb.describe()
        return
    if a.cmd == "get":
        want = a.fragment
        frag = vb.fragments[int(want)] if want.isdigit() else next(f for f in vb.fragments if f["name"] == want)
        open(a.out, "wb").write(frag["data"])
        print(f"wrote {a.out} ({len(frag['data'])} bytes)")
        return
    ramdisk = open(a.ramdisk, "rb").read()
    image = vb.build(ramdisk)
    if a.no_footer:
        out = image
    else:
        out = footed(image, "vendor_boot", a.partition_size)
    open(a.out, "wb").write(out)
    print(f"wrote {a.out}: image {len(image)} bytes, file {len(out)} bytes, ramdisk {len(ramdisk)}")


if __name__ == "__main__":
    main()
