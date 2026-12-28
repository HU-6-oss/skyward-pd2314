"""把打好的 Skyward vendor_boot 里的 vr.ko 探针去掉，并重打包。

用法：strip_probe.py <src.img> <out.img>

只做两件事：
  1. 删掉两份 vr.ko（lib/modules/vr.ko 与 lib/modules/5.10-gki/vr.ko）
  2. 清掉 modules.load / modules.load.recovery / modules.dep 里对它的引用
其余条目一字节不动，ramdisk 仍按 zstd 重压，末尾补未签名 vbmeta + AVB footer。
"""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
try:
    import zstandard  # noqa: E402
except ImportError:
    raise SystemExit('python module zstandard is missing; run: pip install zstandard')
import ramdisk as rd  # noqa: E402
import vendor_boot as vb  # noqa: E402

DROP = {'lib/modules/vr.ko', 'lib/modules/5.10-gki/vr.ko'}
LISTS = ['modules.load', 'modules.load.recovery', 'modules.dep']
LIST_DIRS = ['lib/modules', 'lib/modules/5.10-gki']


def main():
    src, out_path = sys.argv[1], sys.argv[2]
    size = os.path.getsize(src)

    img = vb.VendorBoot(open(src, 'rb').read())
    raw = img.fragments[0]['data']
    magic = raw[:4].hex()
    if magic == '28b52ffd':
        cpio = zstandard.ZstdDecompressor().decompress(raw, max_output_size=800 << 20)
    else:
        raise SystemExit(f'ramdisk is {magic}, not zstd')
    entries = rd.parse(cpio)
    print(f'原位: {len(entries)} 条目, {len(cpio):,} B')

    list_names = {f'{d}/{n}' for d in LIST_DIRS for n in LISTS}
    out = []
    dropped = 0
    for e in entries:
        if e.name in DROP:
            print(f'  删除 {e.name} ({len(e.data):,} B)')
            dropped += 1
            continue
        if e.name in list_names:
            lines = e.data.decode('latin1').splitlines(keepends=True)
            kept = [l for l in lines if 'vr.ko' not in l]
            if len(kept) != len(lines):
                print(f'  {e.name}: {len(lines)} -> {len(kept)} 行')
                e.data = ''.join(kept).encode('latin1')
        out.append(e)

    names = [e.name for e in out]
    for need in ('system/bin/recovery', 'skyward/system-init', 'skyward/device.toml'):
        if need not in names:
            raise SystemExit(f'缺 {need}，镜像不完整')
    if any('vr.ko' in n for n in names):
        raise SystemExit('还有 vr.ko 残留')

    newcpio = rd.encode(out)
    print(f'新 cpio: {len(out)} 条目, {len(newcpio):,} B（删了 {dropped} 个）')
    comp = zstandard.ZstdCompressor(level=12, threads=-1).compress(newcpio)
    print(f'zstd: {len(comp):,} B')

    image = vb.footed(img.build(comp), 'vendor_boot', size)
    os.makedirs(os.path.dirname(os.path.abspath(out_path)), exist_ok=True)
    open(out_path, 'wb').write(image)
    print(f'产物: {out_path}  {len(image):,} B')


if __name__ == '__main__':
    main()
