//! The `vendor_boot` image: the ramdisk the recovery runs from on phones
//! that carry no recovery partition of their own, with the device tree
//! blob, the vendor ramdisk table and the bootconfig that follow it.

use anyhow::{bail, ensure, Context, Result};

const MAGIC: &[u8; 8] = b"VNDRBOOT";
const PAGE: usize = 4096;
/// The end of the version 4 header: what it says at 2096 is its own size.
const DTB_SIZE_AT: usize = 2100;
const TABLE_SIZE_AT: usize = 2112;
const ENTRY_NUM_AT: usize = 2116;
const ENTRY_SIZE_AT: usize = 2120;
const BOOTCONFIG_SIZE_AT: usize = 2124;
/// Where the header keeps the size of the vendor ramdisk.
const RAMDISK_SIZE_AT: usize = 24;
/// The one fragment the ramdisk `build` puts in: the type a recovery
/// ramdisk is, and the only one this image carries.
const FRAGMENT_RECOVERY: u32 = 1;

/// A `vendor_boot` image split into its parts, so that the ramdisk can be
/// changed and the rest kept as it was.
pub struct VendorBootImage {
    /// The header, as far as it says it runs.
    pub header: Vec<u8>,
    pub page: usize,
    /// The vendor ramdisk: the one fragment it carries.
    pub ramdisk: Vec<u8>,
    pub dtb: Vec<u8>,
    table: Vec<u8>,
    bootconfig: Vec<u8>,
    fragment_type: u32,
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().expect("four bytes"))
}

fn align(n: usize, unit: usize) -> usize {
    n.div_ceil(unit) * unit
}

impl VendorBootImage {
    /// Whether `bytes` are a `vendor_boot` image rather than a boot image.
    pub fn is_vendor_boot(bytes: &[u8]) -> bool {
        bytes.len() >= PAGE && &bytes[..8] == MAGIC
    }

    /// The image `bytes` hold, as a partition holds it.
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        ensure!(Self::is_vendor_boot(bytes), "not a vendor_boot image: it starts with {:?}", &bytes[..8.min(bytes.len())]);
        let version = u32_at(bytes, 8);
        ensure!(version >= 3, "vendor_boot header version {version} predates the vendor ramdisk table");
        let header_size = u32_at(bytes, 2096) as usize;
        ensure!(header_size >= 2128 && header_size <= PAGE, "a {header_size}-byte vendor_boot header is not one this packs");
        let page = u32_at(bytes, 12) as usize;
        ensure!(page.is_power_of_two() && page >= header_size, "{page} is not a page size the header can be written on");
        let ramdisk_size = u32_at(bytes, RAMDISK_SIZE_AT) as usize;
        let dtb_size = u32_at(bytes, DTB_SIZE_AT) as usize;
        let table_size = u32_at(bytes, TABLE_SIZE_AT) as usize;
        let entry_num = u32_at(bytes, ENTRY_NUM_AT) as usize;
        let entry_size = u32_at(bytes, ENTRY_SIZE_AT) as usize;
        let bootconfig_size = u32_at(bytes, BOOTCONFIG_SIZE_AT) as usize;

        let ramdisk_at = page;
        let dtb_at = ramdisk_at + align(ramdisk_size, page);
        let table_at = dtb_at + align(dtb_size, page);
        let bootconfig_at = table_at + align(table_size, page);
        let end = bootconfig_at + align(bootconfig_size, page);
        ensure!(end <= bytes.len(), "the image's parts run past its {}-byte end", bytes.len());
        // One fragment, as a recovery ramdisk is: another kind of vendor_boot
        // keeps several, and moving one of them would move the others.
        ensure!(entry_num == 1 && entry_size >= 12 && table_size >= entry_size, "a vendor_boot of {entry_num} ramdisk fragments is not one this packs");
        let fragment_type = u32_at(bytes, table_at + 8);

        Ok(VendorBootImage {
            header: bytes[..header_size].to_vec(),
            page,
            ramdisk: bytes[ramdisk_at..ramdisk_at + ramdisk_size].to_vec(),
            dtb: bytes[dtb_at..dtb_at + dtb_size].to_vec(),
            table: bytes[table_at..table_at + table_size].to_vec(),
            bootconfig: bytes[bootconfig_at..bootconfig_at + bootconfig_size].to_vec(),
            fragment_type,
        })
    }

    /// A copy with `ramdisk` in place of the fragment's.
    pub fn with_ramdisk(&self, ramdisk: Vec<u8>) -> Self {
        VendorBootImage {
            header: self.header.clone(),
            page: self.page,
            ramdisk,
            dtb: self.dtb.clone(),
            table: self.table.clone(),
            bootconfig: self.bootconfig.clone(),
            fragment_type: self.fragment_type,
        }
    }

    /// The image, laid out as it was: header, ramdisk, dtb, table and
    /// bootconfig, each starting on a page.
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        let mut header = self.header.clone();
        header[RAMDISK_SIZE_AT..RAMDISK_SIZE_AT + 4].copy_from_slice(&u32::try_from(self.ramdisk.len()).context("ramdisk size")?.to_le_bytes());
        let mut table = self.table.clone();
        // The entry's size and where it starts in the ramdisk area, which a
        // single fragment always starts at.
        table[0..4].copy_from_slice(&u32::try_from(self.ramdisk.len()).context("ramdisk size")?.to_le_bytes());
        table[4..8].copy_from_slice(&0u32.to_le_bytes());
        table[8..12].copy_from_slice(&self.fragment_type.to_le_bytes());

        let mut out = Vec::new();
        out.extend_from_slice(&header);
        pad(&mut out, self.page);
        out.extend_from_slice(&self.ramdisk);
        pad(&mut out, self.page);
        out.extend_from_slice(&self.dtb);
        pad(&mut out, self.page);
        out.extend_from_slice(&table);
        pad(&mut out, self.page);
        out.extend_from_slice(&self.bootconfig);
        pad(&mut out, self.page);
        Ok(out)
    }
}

fn pad(out: &mut Vec<u8>, page: usize) {
    out.resize(align(out.len(), page), 0);
}

/// The fragment type a recovery ramdisk is, for a `vendor_boot` built from
/// nothing but one.
pub const RECOVERY_FRAGMENT: u32 = FRAGMENT_RECOVERY;

/// Refuse a `vendor_boot` whose fragments are not the one a recovery is
/// packed into.
pub fn only_recovery_fragment(image: &VendorBootImage) -> Result<()> {
    if image.fragment_type != FRAGMENT_RECOVERY {
        bail!("the vendor_boot's ramdisk is fragment type {}, not a recovery ramdisk", image.fragment_type);
    }
    Ok(())
}
