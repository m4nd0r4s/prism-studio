//! `.prismpkg`: a zip archive with **stored** (uncompressed) entries.
//!
//! Written by [`write`] byte for byte the same for the same files (sorted names, a fixed time), so
//! a package's archive hash is stable. [`read`] accepts only what [`write`] makes (stored entries,
//! no zip64, no encryption) and says so for anything else: an archive from another tool is
//! repacked with `prism pkg pack`. Paths are checked as they are read: no absolute paths, no `..`,
//! no backslashes (a zip that escapes its folder is refused, not extracted).

use std::fmt;

/// Most files in one archive.
pub const MAX_FILES: usize = 20_000;
/// Most bytes in one archive, unpacked.
pub const MAX_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub enum ZipError {
    /// Not a zip archive, or a truncated one.
    Malformed(String),
    /// A zip feature this reader does not do.
    Unsupported(String),
    /// A path that is not safe to extract.
    UnsafePath(String),
    /// A checksum that does not match.
    Corrupt(String),
    /// Too many files or too many bytes.
    TooBig(String),
}

impl fmt::Display for ZipError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ZipError::Malformed(m) => write!(f, "not a valid .prismpkg: {m}"),
            ZipError::Unsupported(m) => write!(f, "unsupported zip: {m}"),
            ZipError::UnsafePath(p) => write!(f, "unsafe path in the archive: {p}"),
            ZipError::Corrupt(p) => write!(f, "corrupt archive: checksum of {p} does not match"),
            ZipError::TooBig(m) => write!(f, "archive too big: {m}"),
        }
    }
}

impl std::error::Error for ZipError {}

/// CRC-32 (IEEE), the zip one.
pub fn crc32(bytes: &[u8]) -> u32 {
    static TABLE: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let table = TABLE.get_or_init(|| {
        let mut t = [0u32; 256];
        for (i, slot) in t.iter_mut().enumerate() {
            let mut c = i as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 {
                    0xEDB8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
            }
            *slot = c;
        }
        t
    });
    let mut c = !0u32;
    for &b in bytes {
        c = table[((c ^ u32::from(b)) & 0xFF) as usize] ^ (c >> 8);
    }
    !c
}

/// Whether `path` is a safe relative archive path.
pub fn safe_path(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with('/')
        && !path.contains('\\')
        && !path.contains('\0')
        && !path
            .split('/')
            .any(|s| s == ".." || s == "." || s.is_empty())
        && !(path.len() > 1 && path.as_bytes()[1] == b':')
}

const DOS_DATE: u16 = 0x0021; // 1980-01-01
const UTF8: u16 = 1 << 11;

fn put16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn put32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

/// An archive of `files` (`(path, bytes)`), entries sorted by path.
pub fn write(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut sorted: Vec<&(String, Vec<u8>)> = files.iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in sorted {
        let offset = out.len() as u32;
        let crc = crc32(data);
        // local file header
        put32(&mut out, 0x0403_4b50);
        put16(&mut out, 20);
        put16(&mut out, UTF8);
        put16(&mut out, 0); // stored
        put16(&mut out, 0); // time
        put16(&mut out, DOS_DATE);
        put32(&mut out, crc);
        put32(&mut out, data.len() as u32);
        put32(&mut out, data.len() as u32);
        put16(&mut out, name.len() as u16);
        put16(&mut out, 0);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);
        // central directory header
        put32(&mut central, 0x0201_4b50);
        put16(&mut central, 20);
        put16(&mut central, 20);
        put16(&mut central, UTF8);
        put16(&mut central, 0);
        put16(&mut central, 0);
        put16(&mut central, DOS_DATE);
        put32(&mut central, crc);
        put32(&mut central, data.len() as u32);
        put32(&mut central, data.len() as u32);
        put16(&mut central, name.len() as u16);
        put16(&mut central, 0);
        put16(&mut central, 0);
        put16(&mut central, 0);
        put16(&mut central, 0);
        put32(&mut central, 0);
        put32(&mut central, offset);
        central.extend_from_slice(name.as_bytes());
    }
    let cd_offset = out.len() as u32;
    let count = files.len() as u16;
    out.extend_from_slice(&central);
    put32(&mut out, 0x0605_4b50);
    put16(&mut out, 0);
    put16(&mut out, 0);
    put16(&mut out, count);
    put16(&mut out, count);
    put32(&mut out, central.len() as u32);
    put32(&mut out, cd_offset);
    put16(&mut out, 0);
    out
}

fn u16_at(b: &[u8], i: usize) -> Result<u16, ZipError> {
    b.get(i..i + 2)
        .map(|s| u16::from_le_bytes([s[0], s[1]]))
        .ok_or_else(|| ZipError::Malformed("truncated".into()))
}

fn u32_at(b: &[u8], i: usize) -> Result<u32, ZipError> {
    b.get(i..i + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
        .ok_or_else(|| ZipError::Malformed("truncated".into()))
}

/// The files of an archive, in archive order. Directory entries are skipped.
pub fn read(bytes: &[u8]) -> Result<Vec<(String, Vec<u8>)>, ZipError> {
    // the end-of-central-directory record, scanned back from the end (a comment may follow it)
    let start = bytes.len().saturating_sub(22 + 65_535);
    let eocd = (start..bytes.len().saturating_sub(21))
        .rev()
        .find(|&i| bytes[i..].starts_with(&[0x50, 0x4b, 0x05, 0x06]))
        .ok_or_else(|| ZipError::Malformed("no end-of-archive record".into()))?;
    let count = u16_at(bytes, eocd + 10)? as usize;
    let cd_size = u32_at(bytes, eocd + 12)? as usize;
    let cd_offset = u32_at(bytes, eocd + 16)? as usize;
    if count == 0xFFFF || cd_offset == 0xFFFF_FFFF {
        return Err(ZipError::Unsupported("zip64".into()));
    }
    if count > MAX_FILES {
        return Err(ZipError::TooBig(format!("{count} files")));
    }
    if cd_offset
        .checked_add(cd_size)
        .is_none_or(|e| e > bytes.len())
    {
        return Err(ZipError::Malformed(
            "the directory is outside the file".into(),
        ));
    }
    let mut out = Vec::with_capacity(count);
    let mut total = 0u64;
    let mut at = cd_offset;
    for _ in 0..count {
        if u32_at(bytes, at)? != 0x0201_4b50 {
            return Err(ZipError::Malformed("bad directory entry".into()));
        }
        let flags = u16_at(bytes, at + 8)?;
        let method = u16_at(bytes, at + 10)?;
        let crc = u32_at(bytes, at + 16)?;
        let csize = u32_at(bytes, at + 20)? as usize;
        let usize_ = u32_at(bytes, at + 24)? as usize;
        let nlen = u16_at(bytes, at + 28)? as usize;
        let xlen = u16_at(bytes, at + 30)? as usize;
        let clen = u16_at(bytes, at + 32)? as usize;
        let local = u32_at(bytes, at + 42)? as usize;
        let name = bytes
            .get(at + 46..at + 46 + nlen)
            .ok_or_else(|| ZipError::Malformed("truncated".into()))?;
        let name = String::from_utf8(name.to_vec())
            .map_err(|_| ZipError::Malformed("a name is not UTF-8".into()))?;
        at += 46 + nlen + xlen + clen;
        if name.ends_with('/') {
            continue;
        }
        if flags & 1 != 0 {
            return Err(ZipError::Unsupported(format!("{name} is encrypted")));
        }
        if method != 0 {
            return Err(ZipError::Unsupported(format!(
                "{name} is compressed (method {method}); repack the package with `prism pkg pack`"
            )));
        }
        if csize == 0xFFFF_FFFF || usize_ == 0xFFFF_FFFF {
            return Err(ZipError::Unsupported("zip64".into()));
        }
        if !safe_path(&name) {
            return Err(ZipError::UnsafePath(name));
        }
        total += usize_ as u64;
        if total > MAX_BYTES {
            return Err(ZipError::TooBig(format!("more than {MAX_BYTES} bytes")));
        }
        if u32_at(bytes, local)? != 0x0403_4b50 {
            return Err(ZipError::Malformed(format!("bad local header of {name}")));
        }
        let lname = u16_at(bytes, local + 26)? as usize;
        let lextra = u16_at(bytes, local + 28)? as usize;
        let data_at = local + 30 + lname + lextra;
        let data = bytes
            .get(data_at..data_at + csize)
            .ok_or_else(|| ZipError::Malformed(format!("{name} runs past the end")))?;
        if crc32(data) != crc {
            return Err(ZipError::Corrupt(name));
        }
        out.push((name, data.to_vec()));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files() -> Vec<(String, Vec<u8>)> {
        vec![
            ("package.toml".into(), b"[package]\n".to_vec()),
            ("assets/a.txt".into(), b"hello".to_vec()),
            ("assets/empty".into(), Vec::new()),
        ]
    }

    #[test]
    fn crc32_matches_the_known_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn it_round_trips_and_is_deterministic() {
        let a = write(&files());
        let mut reversed = files();
        reversed.reverse();
        assert_eq!(a, write(&reversed), "same files, same bytes, any order");
        let mut back = read(&a).unwrap();
        back.sort();
        let mut want = files();
        want.sort();
        assert_eq!(back, want);
    }

    #[test]
    fn it_refuses_unsafe_paths_corruption_and_junk() {
        for bad in ["../x", "/abs", "a//b", "a\\b", "./a", ""] {
            let z = write(&[(bad.to_string(), b"x".to_vec())]);
            assert!(matches!(read(&z), Err(ZipError::UnsafePath(_))), "{bad:?}");
        }
        let mut z = write(&files());
        let i = z.iter().position(|&b| b == b'h').unwrap();
        z[i] = b'H'; // a flipped byte of "hello"
        assert!(matches!(read(&z), Err(ZipError::Corrupt(_))));
        assert!(matches!(read(b"not a zip"), Err(ZipError::Malformed(_))));
        assert!(matches!(read(&[]), Err(ZipError::Malformed(_))));
    }

    #[test]
    fn a_compressed_entry_says_how_to_fix_it() {
        let mut z = write(&files());
        // flip the method of the first central entry to deflate
        let cd = u32::from_le_bytes(z[z.len() - 6..z.len() - 2].try_into().unwrap()) as usize;
        z[cd + 10] = 8;
        let e = read(&z).unwrap_err().to_string();
        assert!(e.contains("prism pkg pack"), "{e}");
    }
}
