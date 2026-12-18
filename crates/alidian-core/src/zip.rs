//! Files packed into one zip archive, stored without compression: label
//! exports are many small text and class files, and every unzip tool reads
//! stored entries.

/// The CRC-32 table (the polynomial zip uses, reflected).
const TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut n = 0;
    while n < 256 {
        let mut c = n as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            k += 1;
        }
        table[n] = c;
        n += 1;
    }
    table
};

/// The CRC-32 of `data`, as zip records it.
pub fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c = TABLE[((c ^ u32::from(b)) & 0xFF) as usize] ^ (c >> 8);
    }
    c ^ 0xFFFF_FFFF
}

/// A date and time as zip's headers keep them (MS-DOS form), from a
/// calendar date and time of day; years before 1980 become 1980.
pub fn dos_time(year: u32, month: u32, day: u32, hour: u32, minute: u32, second: u32) -> [u16; 2] {
    let year = year.clamp(1980, 2107) - 1980;
    let date = (year << 9) | (month.clamp(1, 12) << 5) | day.clamp(1, 31);
    let time = (hour.min(23) << 11) | (minute.min(59) << 5) | (second.min(59) / 2);
    [date as u16, time as u16]
}

/// `files` (name and bytes) as one zip archive, each stored as it is, dated
/// `when` (from `dos_time`). Names use forward slashes for folders.
pub fn store(files: &[(String, Vec<u8>)], when: [u16; 2]) -> Result<Vec<u8>, String> {
    const TOO_BIG: &str = "These files are too big for one zip archive (4 GB at most).";
    if files.len() > usize::from(u16::MAX) {
        return Err("These are too many files for one zip archive (65,535 at most).".into());
    }
    let [date, time] = when;
    let mut out: Vec<u8> = Vec::new();
    let mut central: Vec<u8> = Vec::new();
    let small = |n: usize| u32::try_from(n).ok().filter(|v| *v < u32::MAX).ok_or(TOO_BIG);
    for (name, data) in files {
        let name = name.as_bytes();
        let name_len = u16::try_from(name.len()).map_err(|_| "A file name is too long for a zip archive.")?;
        let (crc, size, at) = (crc32(data), small(data.len())?, small(out.len())?);
        // The parts both headers share: version, flags (names in UTF-8), stored, date, CRC and sizes.
        let mut shared = Vec::with_capacity(26);
        shared.extend_from_slice(&20u16.to_le_bytes());
        shared.extend_from_slice(&0x0800u16.to_le_bytes());
        shared.extend_from_slice(&0u16.to_le_bytes());
        shared.extend_from_slice(&time.to_le_bytes());
        shared.extend_from_slice(&date.to_le_bytes());
        shared.extend_from_slice(&crc.to_le_bytes());
        shared.extend_from_slice(&size.to_le_bytes());
        shared.extend_from_slice(&size.to_le_bytes());
        shared.extend_from_slice(&name_len.to_le_bytes());
        shared.extend_from_slice(&0u16.to_le_bytes());

        out.extend_from_slice(&0x0403_4B50u32.to_le_bytes());
        out.extend_from_slice(&shared);
        out.extend_from_slice(name);
        out.extend_from_slice(data);

        central.extend_from_slice(&0x0201_4B50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes()); // made by
        central.extend_from_slice(&shared);
        central.extend_from_slice(&[0u8; 10]); // comment length, disk, inner and outer attributes
        central.extend_from_slice(&at.to_le_bytes());
        central.extend_from_slice(name);
    }
    let (count, central_at, central_size) = (files.len() as u16, small(out.len())?, small(central.len())?);
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4B50u32.to_le_bytes());
    out.extend_from_slice(&[0u8; 4]); // this disk, the directory's disk
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&central_size.to_le_bytes());
    out.extend_from_slice(&central_at.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    Ok(out)
}
