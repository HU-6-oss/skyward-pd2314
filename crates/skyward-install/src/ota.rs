//! update_engine_sideload, the phone's own program that applies an A/B
//! update package: how it is started, and what it reports while it works.

/// Where the recovery ramdisk keeps it.
pub const PROGRAM: &str = "/system/bin/update_engine_sideload";

/// One payload update_engine is to apply, and where it finds it: the
/// package itself, served for the main payload, or a package beside it.
pub struct Source<'a> {
    pub path: &'a str,
    pub offset: u64,
    pub size: u64,
    /// payload_properties.txt, handed to update_engine as its headers.
    pub properties: &'a str,
}

/// Which names the engine reads its arguments by. Stock builds take
/// `--payload`, `--offset`, `--headers` and `--size`. Some builds — vivo's,
/// as on PD2314 — still show those flags in their help, but never read
/// them: they take `--payloads`, `--offsets`, `--sizes` and `--headers_pair`
/// instead, one entry per payload in each list, joined with `|`. Given the
/// stock names they fall back on their defaults (`file:///data/payload.bin`,
/// offset 0, size 0, no headers) and stop at once with "payloads size do not
/// match", every payload needing a header of its own. `--help` names the
/// flags a build reads, so ask it.
fn reads_lists() -> bool {
    let Ok(out) = std::process::Command::new(PROGRAM).arg("--help").output() else { return false };
    let help = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    help.contains("--payloads")
}

/// Its arguments for `sources`; it writes its status lines to `status_fd`.
pub fn arguments(sources: &[Source<'_>], status_fd: i32) -> Vec<String> {
    arguments_for(reads_lists(), sources, status_fd)
}

fn arguments_for(lists: bool, sources: &[Source<'_>], status_fd: i32) -> Vec<String> {
    let first = sources.first().expect("an update has a main payload");
    if lists {
        let join = |values: Vec<String>| values.join("|");
        let paths = join(sources.iter().map(|source| format!("file://{}", source.path)).collect());
        let offsets = join(sources.iter().map(|source| source.offset.to_string()).collect());
        let sizes = join(sources.iter().map(|source| source.size.to_string()).collect());
        let headers = join(sources.iter().map(|source| source.properties.to_string()).collect());
        return vec![
            format!("--payloads={paths}"),
            format!("--offsets={offsets}"),
            format!("--sizes={sizes}"),
            format!("--headers_pair={headers}"),
            format!("--status_fd={status_fd}"),
        ];
    }
    vec![
        format!("--payload=file://{}", first.path),
        format!("--offset={}", first.offset),
        format!("--headers={}", first.properties),
        format!("--status_fd={status_fd}"),
    ]
}

/// A line it writes to the status descriptor that matters here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Step 1 writes the partitions; step 2 runs the package's last steps,
    /// after the written partitions are read back.
    Step(u32),
    /// It failed with this error code.
    Error(i32),
}

pub fn status(line: &str) -> Option<Status> {
    let text = line.strip_prefix("ui_print ")?;
    if let Some(step) = text.strip_prefix("Step ") {
        return step.split_once('/')?.0.parse().ok().map(Status::Step);
    }
    let code = text.strip_prefix("Error applying update: ")?;
    code.split_whitespace().next()?.parse().ok().map(Status::Error)
}

/// What its log on stderr tells beyond the status lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Log {
    /// A partition the payload writes, listed once before writing starts.
    Partition(String),
    /// Super has no room for snapshots, so it writes over the partitions
    /// of the slot the phone runs from.
    Overwriting,
    /// It started reading back the `index`th partition it wrote, from 0.
    Hashing { index: usize, partition: String },
}

pub fn log(line: &str) -> Option<Log> {
    if let Some(rest) = after(line, "PartitionInfo new ") {
        let (name, _) = rest.split_once(' ')?;
        return Some(Log::Partition(name.to_string()));
    }
    if line.contains("Will overwrite existing partitions.") {
        return Some(Log::Overwriting);
    }
    let rest = after(line, "Hashing partition ")?;
    let (index, rest) = rest.split_once(" (")?;
    let (name, _) = rest.split_once(')')?;
    Some(Log::Hashing { index: index.parse().ok()?, partition: name.to_string() })
}

fn after<'a>(line: &'a str, marker: &str) -> Option<&'a str> {
    line.find(marker).map(|at| &line[at + marker.len()..])
}

/// What an update_engine error code comes down to for whoever installs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    /// The package is not signed with the keys this phone trusts.
    Signature,
    /// The package is damaged.
    Damaged,
    /// It is older than what the recovery allows.
    Older,
    /// Super has no room for the new partitions.
    NoSpace,
    /// Reading the package failed: the computer stopped sending.
    Transfer,
    /// Writing a partition failed.
    Write,
    /// The written partitions read back wrong.
    Verify,
    /// The package's own last step failed.
    PostInstall,
    /// The package is in a format this update_engine does not know.
    Unsupported,
    Other,
}

impl Trouble {
    pub fn of(code: i32) -> Trouble {
        match code {
            12 | 18 | 22 | 24 | 25 | 26 | 33 | 39 => Trouble::Signature,
            10 | 11 | 21 | 23 | 27 | 28 | 29 | 32 | 38 => Trouble::Damaged,
            51 => Trouble::Older,
            60 => Trouble::NoSpace,
            9 => Trouble::Transfer,
            7 | 14 | 20 => Trouble::Write,
            15 | 16 | 47 | 56 => Trouble::Verify,
            5 | 63 => Trouble::PostInstall,
            6 | 17 | 44 | 45 => Trouble::Unsupported,
            _ => Trouble::Other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::package::Metadata;

    fn source<'a>(properties: &'a str) -> Source<'a> {
        Source { path: "/sideload/package.zip", offset: 2365, size: 7_103_041_280, properties }
    }

    #[test]
    fn the_command_line_is_the_one_recovery_builds() {
        assert_eq!(
            arguments_for(false, &[source("FILE_HASH=abc=\nFILE_SIZE=7103041280\n")], 9),
            [
                "--payload=file:///sideload/package.zip",
                "--offset=2365",
                "--headers=FILE_HASH=abc=\nFILE_SIZE=7103041280\n",
                "--status_fd=9",
            ]
        );
    }

    #[test]
    fn an_engine_that_reads_lists_gets_one_entry_in_each() {
        assert_eq!(
            arguments_for(true, &[source("FILE_HASH=abc=\nFILE_SIZE=6801150047\n")], 9),
            [
                "--payloads=file:///sideload/package.zip",
                "--offsets=2365",
                "--sizes=7103041280",
                "--headers_pair=FILE_HASH=abc=\nFILE_SIZE=6801150047\n",
                "--status_fd=9",
            ]
        );
    }

    #[test]
    fn a_package_beside_the_main_one_adds_an_entry_to_each_list() {
        let main = Source { path: "/sideload/package.zip", offset: 1380, size: 6_801_150_047, properties: "FILE_SIZE=6801150047\n" };
        let oem = Source { path: "/tmp/skyward-extra-0.zip", offset: 128, size: 20_000_000, properties: "FILE_SIZE=20000000\n" };
        let vgc = Source { path: "/tmp/skyward-extra-1.zip", offset: 128, size: 12_000_000, properties: "FILE_SIZE=12000000\n" };
        assert_eq!(
            arguments_for(true, &[main, oem, vgc], 9),
            [
                "--payloads=file:///sideload/package.zip|file:///tmp/skyward-extra-0.zip|file:///tmp/skyward-extra-1.zip",
                "--offsets=1380|128|128",
                "--sizes=6801150047|20000000|12000000",
                "--headers_pair=FILE_SIZE=6801150047\n|FILE_SIZE=20000000\n|FILE_SIZE=12000000\n",
                "--status_fd=9",
            ]
        );
    }

    #[test]
    fn status_lines_give_steps_and_errors() {
        assert_eq!(status("ui_print Step 1/2"), Some(Status::Step(1)));
        assert_eq!(status("ui_print Step 2/2"), Some(Status::Step(2)));
        assert_eq!(
            status("ui_print Error applying update: 51 (ErrorCode::kPayloadTimestampError)"),
            Some(Status::Error(51))
        );
        assert_eq!(status("progress 0.5 0"), None);
        assert_eq!(status("set_progress 1"), None);
    }

    #[test]
    fn the_log_names_partitions_and_the_one_being_read_back() {
        assert_eq!(
            log("[INFO:delta_performer.cc(267)] PartitionInfo new vendor_boot sha256: 3f8a size: 100663296"),
            Some(Log::Partition("vendor_boot".into()))
        );
        assert_eq!(
            log("[INFO:filesystem_verifier_action.cc(377)] Hashing partition 3 (odm) on device /dev/block/dm-12"),
            Some(Log::Hashing { index: 3, partition: "odm".into() })
        );
        assert_eq!(
            log("[INFO:dynamic_partition_control_android.cc(1349)] Will overwrite existing partitions. Slot B may be unbootable until update finishes!"),
            Some(Log::Overwriting)
        );
        assert_eq!(log("[INFO:delta_performer.cc(267)] PartitionInfo old odm sha256: 00 size: 4"), None);
        assert_eq!(log("[INFO:delta_performer.cc(108)] Completed 10/400 operations (2%)"), None);
    }

    #[test]
    fn error_codes_come_down_to_their_trouble() {
        assert_eq!(Trouble::of(26), Trouble::Signature);
        assert_eq!(Trouble::of(51), Trouble::Older);
        assert_eq!(Trouble::of(9), Trouble::Transfer);
        assert_eq!(Trouble::of(60), Trouble::NoSpace);
        assert_eq!(Trouble::of(1), Trouble::Other);
    }
}
