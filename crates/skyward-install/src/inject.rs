//! Putting Skyward into the `vendor_boot` a system update has just written,
//! instead of writing an older `vendor_boot` back over it. On a phone whose
//! recovery runs from `vendor_boot`, a package across Android versions
//! brings its own header, device tree and ramdisk; Skyward lays the parts it
//! adds to a ramdisk into that new image, so the two sides of the phone
//! still fit what the system installed.

use anyhow::{bail, ensure, Context, Result};
use sha2::{Digest, Sha256};
use skyward_bootimg::{Entry, Ramdisk, VendorBootImage};
use std::io::Read;

/// The files Skyward brings into a stock ramdisk, copied as the held copy
/// of Skyward carries them.
const SKYWARD_FILES: &[&str] = &[
    "system/bin/recovery",
    "system/bin/7za",
    "system/bin/avbctl",
    "system/bin/resetprop",
    "system/bin/unzip",
    "system/bin/zstd",
    "system/etc/init/skyward-mtp.rc",
    "system/lib64/libhardware.so",
];

/// The block Skyward appends to the stock `init.rc`; it starts with this
/// comment and runs to the end of the file.
const INIT_BLOCK_START: &[u8] = b"# --- skyward usb";

/// What Skyward appends to the stock `prop.default`.
const PROP_ADDED: &[u8] = b"\nro.secure=0\nro.adb.secure=0\nro.debuggable=1\nro.ota.allow_downgrade=true\nro.hardware.gatekeeper=trustonic\n";

/// The wireless supplicant Skyward adds to the stock VINTF manifest.
const WIFI_HAL: &[u8] = b"android.hardware.wifi.supplicant";

const GATEKEEPER_SOFT: &str = "vendor/lib64/hw/libSoftGatekeeper.so";
const GATEKEEPER_MC: &str = "vendor/lib64/hw/libMcGatekeeper.so";

/// `skyward` is the `vendor_boot` Skyward ran from, `stock` the one the
/// update has just written into the target slot, and `partition_size` the
/// room the partition has: the new image, Skyward's ramdisk laid into
/// `stock` and an unsigned AVB footer filling the partition.
pub fn into_vendor_boot(skyward: &[u8], stock: &[u8], partition_size: usize, remove_probe: bool) -> Result<Vec<u8>> {
    let ours = VendorBootImage::parse(skyward).context("read the Skyward vendor_boot")?;
    let theirs = VendorBootImage::parse(stock).context("read the newly installed vendor_boot")?;
    let ours_ramdisk = unpack(&ours.ramdisk).context("unpack Skyward's ramdisk")?;
    let mut ramdisk = unpack(&theirs.ramdisk).context("unpack the new vendor_boot's ramdisk")?;

    // The files Skyward carries as they are: the recovery program, the
    // commands linked to it, its own folder and the MTP rules.
    for entry in &ours_ramdisk.entries {
        let carry = SKYWARD_FILES.contains(&entry.name.as_str()) || entry.name == "skyward" || entry.name.starts_with("skyward/");
        if carry {
            upsert(&mut ramdisk, entry);
        }
    }
    if let Some(entry) = ours_ramdisk.find("system/etc/task_profiles.json")
        && ramdisk.find("system/etc/task_profiles.json").is_none()
    {
        upsert(&mut ramdisk, entry);
    }

    // init.rc: the block Skyward adds to the stock one goes onto the new
    // stock one.
    let our_init = ours_ramdisk.find("system/etc/init/hw/init.rc").context("Skyward's ramdisk has no init.rc")?;
    let start = find(&our_init.data, INIT_BLOCK_START).context("Skyward's init.rc has no Skyward block")?;
    let mut block = our_init.data[start..].to_vec();
    if !block.ends_with(b"\n") {
        block.push(b'\n');
    }
    edit_entry(&mut ramdisk, "system/etc/init/hw/init.rc", |mut data| {
        if find(&data, INIT_BLOCK_START).is_none() {
            if !data.ends_with(b"\n") {
                data.push(b'\n');
            }
            data.push(b'\n');
            data.extend_from_slice(&block);
        }
        Ok(data)
    })?;

    // manifest.xml: the supplicant HAL Skyward adds, before the closing tag.
    let our_manifest = ours_ramdisk.find("system/etc/vintf/manifest.xml").context("Skyward's ramdisk has no manifest.xml")?;
    let hal = manifest_hal(&our_manifest.data).context("Skyward's manifest.xml has no supplicant HAL")?;
    edit_entry(&mut ramdisk, "system/etc/vintf/manifest.xml", |mut data| {
        if find(&data, WIFI_HAL).is_none() {
            let end = rfind(&data, b"</manifest>").context("the new manifest.xml has no closing manifest tag")?;
            data.splice(end..end, hal.iter().copied());
        }
        Ok(data)
    })?;

    // gatekeeper: the runtime property names no variant (the boot ramdisk's
    // prop.default replaces the vendor one's), so the service loads
    // gatekeeper.default.so, which the platform rc links to
    // libSoftGatekeeper.so. Skyward's copy of that file holds the Trustonic
    // implementation; ramdisks that carry only libMcGatekeeper.so get it
    // made from that, so the default name reaches the TEE on either layout.
    if let Some(mc) = ramdisk.find(GATEKEEPER_MC).map(|e| e.data.clone()) {
        let mut soft = ramdisk
            .find(GATEKEEPER_SOFT)
            .or_else(|| ours_ramdisk.find(GATEKEEPER_SOFT))
            .cloned()
            .unwrap_or_else(|| Entry {
                name: GATEKEEPER_SOFT.to_string(),
                mode: 0o100644,
                uid: 0,
                gid: 0,
                mtime: 0,
                nlink: 1,
                dev: (0, 0),
                rdev: (0, 0),
                data: Vec::new(),
            });
        soft.data = mc;
        upsert(&mut ramdisk, &soft);
        let _ = skyward_sys::kmsg("install: the default gatekeeper library is the Mc one of the new vendor_boot");
    }

    // prop.default: the same lines added to the stock one.
    edit_entry(&mut ramdisk, "prop.default", |data| {
        let mut out = Vec::with_capacity(data.len() + PROP_ADDED.len());
        let mut rest: &[u8] = &data;
        while !rest.is_empty() {
            let (line, tail) = match rest.iter().position(|&b| b == b'\n') {
                Some(at) => (&rest[..=at], &rest[at + 1..]),
                None => (rest, &rest[rest.len()..]),
            };
            let key = line.split(|&b| b == b'=').next().unwrap_or(b"");
            if key != b"ro.hardware.gatekeeper" {
                out.extend_from_slice(line);
            }
            rest = tail;
        }
        out.extend_from_slice(PROP_ADDED);
        Ok(out)
    })?;

    // vivo's probe module: the stock ramdisk loads it before everything
    // and it cannot be unloaded later; Skyward's image leaves it out, and
    // the new one does too.
    if remove_probe {
        strip_probe(&mut ramdisk);
    }

    let archive = ramdisk.archive().context("pack the new ramdisk")?;
    let compressed = zstd::encode_all(archive.as_slice(), 12).context("compress the new ramdisk")?;
    let image = theirs.with_ramdisk(compressed).to_bytes().context("build the new vendor_boot")?;
    footed(&image, "vendor_boot", partition_size)
}

/// Leave out the probe module `vr.ko` and every list entry that names it,
/// as `tools/pd2314/strip_probe.py` does to the image built on a computer.
fn strip_probe(ramdisk: &mut Ramdisk) {
    const PROBES: [&str; 2] = ["lib/modules/vr.ko", "lib/modules/5.10-gki/vr.ko"];
    const LISTS: [&str; 6] = [
        "lib/modules/modules.load",
        "lib/modules/modules.load.recovery",
        "lib/modules/modules.dep",
        "lib/modules/5.10-gki/modules.load",
        "lib/modules/5.10-gki/modules.load.recovery",
        "lib/modules/5.10-gki/modules.dep",
    ];
    let mut probes = 0usize;
    ramdisk.entries.retain(|e| {
        let drop = PROBES.contains(&e.name.as_str());
        if drop { probes += 1; }
        !drop
    });
    for entry in &mut ramdisk.entries {
        if LISTS.contains(&entry.name.as_str()) {
            let kept: Vec<u8> = entry
                .data
                .split_inclusive(|&b| b == b'\n')
                .filter(|line| find(line, b"vr.ko").is_none())
                .flatten()
                .copied()
                .collect();
            entry.data = kept;
        }
    }
    let _ = skyward_sys::kmsg(&format!("install: left out {probes} vr.ko probe module(s) of the new vendor_boot"));
}

fn upsert(ramdisk: &mut Ramdisk, entry: &Entry) {
    match ramdisk.entries.iter_mut().find(|e| e.name == entry.name) {
        Some(existing) => *existing = entry.clone(),
        None => ramdisk.entries.push(entry.clone()),
    }
}

fn edit_entry(ramdisk: &mut Ramdisk, name: &str, edit: impl FnOnce(Vec<u8>) -> Result<Vec<u8>>) -> Result<()> {
    let entry = ramdisk.entries.iter_mut().find(|e| e.name == name).with_context(|| format!("the new ramdisk has no {name}"))?;
    entry.data = edit(std::mem::take(&mut entry.data))?;
    Ok(())
}

/// The supplicant HAL entry of a VINTF manifest, from its opening tag to
/// its closing one.
fn manifest_hal(manifest: &[u8]) -> Result<Vec<u8>> {
    let at = find(manifest, WIFI_HAL).context("no supplicant HAL")?;
    let start = rfind(&manifest[..at], b"<hal ").context("the supplicant HAL has no opening tag")?;
    let close = find(&manifest[at..], b"</hal>").context("the supplicant HAL has no closing tag")?;
    let end = at + close + b"</hal>".len();
    Ok(manifest[start..end].to_vec())
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn rfind(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).rposition(|w| w == needle)
}

/// A ramdisk as a vendor_boot carries it: zstd, LZ4 either framing, or a
/// bare newc archive.
fn unpack(bytes: &[u8]) -> Result<Ramdisk> {
    let mut archive = Vec::new();
    if bytes.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]) {
        zstd::stream::read::Decoder::new(bytes).context("unpack a zstd ramdisk")?.read_to_end(&mut archive).context("read the zstd ramdisk")?;
    } else if bytes.starts_with(&[0x02, 0x21, 0x4c, 0x18]) || bytes.starts_with(&[0x04, 0x22, 0x4d, 0x18]) {
        lz4_flex::frame::FrameDecoder::new(bytes).read_to_end(&mut archive).context("unpack an lz4 ramdisk")?;
    } else if bytes.starts_with(b"070701") {
        archive = bytes.to_vec();
    } else {
        bail!("a ramdisk packed in an unknown way, starting {:02x?}", &bytes[..bytes.len().min(4)]);
    }
    Ramdisk::from_archive(&archive)
}

/// `image` grown to fill a `partition_size`-byte partition named
/// `partition`, ending in an unsigned vbmeta image and the footer locating
/// it, as `skyward-pack` lays out the image Skyward is built into.
fn footed(image: &[u8], partition: &str, partition_size: usize) -> Result<Vec<u8>> {
    const BLOCK: usize = 4096;
    const FOOTER_LEN: usize = 64;
    const HEADER_LEN: usize = 256;
    const TAG_HASH: u64 = 2;
    const RELEASE: &[u8] = b"skyward-pack";

    let salt = Sha256::digest(image).to_vec();
    let digest = Sha256::new().chain_update(&salt).chain_update(image).finalize().to_vec();
    let mut d = Vec::new();
    d.extend_from_slice(&TAG_HASH.to_be_bytes());
    d.extend_from_slice(&0u64.to_be_bytes());
    d.extend_from_slice(&(image.len() as u64).to_be_bytes());
    let mut algorithm = [0u8; 32];
    algorithm[..6].copy_from_slice(b"sha256");
    d.extend_from_slice(&algorithm);
    for n in [partition.len(), salt.len(), digest.len(), 0] {
        d.extend_from_slice(&(n as u32).to_be_bytes());
    }
    d.extend_from_slice(&[0; 60]);
    d.extend_from_slice(partition.as_bytes());
    d.extend_from_slice(&salt);
    d.extend_from_slice(&digest);
    d.resize(d.len().next_multiple_of(8), 0);
    let following = (d.len() - 16) as u64;
    d[8..16].copy_from_slice(&following.to_be_bytes());

    let aux = d.len().next_multiple_of(64);
    let mut v = Vec::with_capacity(HEADER_LEN + aux);
    v.extend_from_slice(b"AVB0");
    v.extend_from_slice(&1u32.to_be_bytes());
    v.extend_from_slice(&0u32.to_be_bytes());
    v.extend_from_slice(&0u64.to_be_bytes());
    v.extend_from_slice(&(aux as u64).to_be_bytes());
    v.extend_from_slice(&0u32.to_be_bytes());
    let n = d.len() as u64;
    for field in [0u64, 0, 0, 0, n, 0, n, 0, 0, n, 0] {
        v.extend_from_slice(&field.to_be_bytes());
    }
    v.extend_from_slice(&0u32.to_be_bytes());
    v.extend_from_slice(&0u32.to_be_bytes());
    v.extend_from_slice(RELEASE);
    v.resize(HEADER_LEN, 0);
    v.extend_from_slice(&d);
    v.resize(HEADER_LEN + aux, 0);

    let offset = image.len().next_multiple_of(BLOCK);
    let end = offset + v.len().next_multiple_of(BLOCK);
    ensure!(end + BLOCK <= partition_size, "a {}-byte image and its vbmeta do not fit {partition_size} bytes", image.len());
    let mut out = Vec::with_capacity(partition_size);
    out.extend_from_slice(image);
    out.resize(offset, 0);
    out.extend_from_slice(&v);
    out.resize(partition_size - FOOTER_LEN, 0);
    out.extend_from_slice(b"AVBf");
    out.extend_from_slice(&1u32.to_be_bytes());
    out.extend_from_slice(&0u32.to_be_bytes());
    for field in [image.len() as u64, offset as u64, v.len() as u64] {
        out.extend_from_slice(&field.to_be_bytes());
    }
    out.resize(partition_size, 0);
    Ok(out)
}
