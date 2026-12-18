//! LZF decompression, as used by compressed PCD files.

use super::IoError;

fn broken() -> IoError {
    IoError::Format("The compressed data in this file is damaged.".into())
}

/// Decompress `input`, which must expand to exactly `expected` bytes.
pub(crate) fn decompress(input: &[u8], expected: usize) -> Result<Vec<u8>, IoError> {
    let mut out: Vec<u8> = Vec::new();
    out.try_reserve_exact(expected).map_err(|_| IoError::Format("The file is too large to decompress in memory.".into()))?;
    let mut ip = 0;
    while ip < input.len() {
        let ctrl = usize::from(input[ip]);
        ip += 1;
        if ctrl < 32 {
            // A run of ctrl + 1 literal bytes.
            let run = input.get(ip..ip + ctrl + 1).ok_or_else(broken)?;
            if out.len() + run.len() > expected {
                return Err(broken());
            }
            out.extend_from_slice(run);
            ip += ctrl + 1;
        } else {
            // A copy of earlier output.
            let mut len = ctrl >> 5;
            if len == 7 {
                len += usize::from(*input.get(ip).ok_or_else(broken)?);
                ip += 1;
            }
            len += 2;
            let low = usize::from(*input.get(ip).ok_or_else(broken)?);
            ip += 1;
            let back = ((ctrl & 0x1F) << 8) + low + 1;
            if back > out.len() || out.len() + len > expected {
                return Err(broken());
            }
            let from = out.len() - back;
            // The source may overlap what is being written, so go byte by byte.
            for k in 0..len {
                let byte = out[from + k];
                out.push(byte);
            }
        }
    }
    if out.len() != expected {
        return Err(broken());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literal_runs() {
        assert_eq!(decompress(&[2, b'a', b'b', b'c'], 3).unwrap(), b"abc");
        assert_eq!(decompress(&[], 0).unwrap(), b"");
    }

    #[test]
    fn overlapping_back_reference() {
        // One literal 'a', then copy 9 bytes from one byte back.
        assert_eq!(decompress(&[0, b'a', 0xE0, 0, 0], 10).unwrap(), b"aaaaaaaaaa");
    }

    #[test]
    fn short_back_reference() {
        // "abc" then copy 3 bytes from three back: "abcabc".
        assert_eq!(decompress(&[2, b'a', b'b', b'c', 0x20, 2], 6).unwrap(), b"abcabc");
    }

    #[test]
    fn damage_is_an_error() {
        assert!(decompress(&[5, b'a'], 6).is_err(), "run past the end of the input");
        assert!(decompress(&[0x20, 0], 3).is_err(), "reference before the start");
        assert!(decompress(&[2, b'a', b'b', b'c'], 2).is_err(), "more output than declared");
        assert!(decompress(&[0, b'a'], 2).is_err(), "less output than declared");
        assert!(decompress(&[0xE0], 9).is_err(), "cut in the middle of a reference");
    }
}
