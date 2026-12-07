//! The record file format (crate documentation, "File format").

use std::io::{self, Write};

use kontofux_fints::store::{Error, Generation, Kind, Record};

const MAGIC: &[u8; 4] = b"HBFS";
const VERSION: u8 = 1;
/// The length of everything before the record's bytes.
pub(crate) const HEADER_LEN: u64 = 4 + 1 + 8 + 8;

fn corrupt(reason: &'static str) -> Error {
    Error::new(Kind::Corrupt).with_source(reason)
}

/// Reads the content of a record file. Untrusted input: a length is only
/// compared, never used to allocate.
pub(crate) fn parse(content: &[u8]) -> Result<Record, Error> {
    let cut_off = || corrupt("the file is too short");
    let (magic, rest) = content.split_first_chunk::<4>().ok_or_else(cut_off)?;
    if magic != MAGIC {
        return Err(corrupt("not a record file"));
    }
    let (version, rest) = rest.split_first_chunk::<1>().ok_or_else(cut_off)?;
    if *version != [VERSION] {
        return Err(corrupt("a record file of an unknown version"));
    }
    let (generation, rest) = rest.split_first_chunk::<8>().ok_or_else(cut_off)?;
    let (len, bytes) = rest.split_first_chunk::<8>().ok_or_else(cut_off)?;
    if u64::from_be_bytes(*len) != u64::try_from(bytes.len()).unwrap_or(u64::MAX) {
        return Err(corrupt("the file is cut off or has trailing data"));
    }
    Ok(Record::new(Generation::new(u64::from_be_bytes(*generation)), bytes.to_vec()))
}

/// Writes `record` as a record file.
pub(crate) fn write(out: &mut impl Write, record: &Record) -> io::Result<()> {
    let len = u64::try_from(record.bytes().len()).unwrap_or(u64::MAX);
    out.write_all(MAGIC)?;
    out.write_all(&[VERSION])?;
    out.write_all(&record.generation().get().to_be_bytes())?;
    out.write_all(&len.to_be_bytes())?;
    out.write_all(record.bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(generation: u64, len: u64, bytes: &[u8]) -> Vec<u8> {
        let mut content = Vec::new();
        content.extend_from_slice(MAGIC);
        content.push(VERSION);
        content.extend_from_slice(&generation.to_be_bytes());
        content.extend_from_slice(&len.to_be_bytes());
        content.extend_from_slice(bytes);
        content
    }

    #[test]
    fn a_record_file_is_read_back_exactly() {
        let record = parse(&file(7, 3, b"abc")).unwrap();
        assert_eq!((record.generation(), record.bytes()), (Generation::new(7), &b"abc"[..]));
        assert_eq!(parse(&file(1, 0, b"")).unwrap().bytes(), b"");
        assert_eq!(HEADER_LEN, file(1, 0, b"").len() as u64);
    }

    #[test]
    fn a_written_record_is_the_file_format() {
        let mut written = Vec::new();
        write(&mut written, &Record::new(Generation::new(7), b"abc".to_vec())).unwrap();
        assert_eq!(written, file(7, 3, b"abc"));
    }

    #[test]
    fn every_damaged_file_is_corrupt_not_half_read() {
        let good = file(7, 3, b"abc");
        for len in 0..good.len() {
            assert_eq!(parse(&good[..len]).unwrap_err().kind(), Kind::Corrupt, "{len}");
        }
        let mut trailing = good.clone();
        trailing.push(0);
        assert_eq!(parse(&trailing).unwrap_err().kind(), Kind::Corrupt);
        let mut foreign = good.clone();
        foreign[0] = b'X';
        assert_eq!(parse(&foreign).unwrap_err().kind(), Kind::Corrupt);
        let mut newer = good;
        newer[4] = VERSION + 1;
        assert_eq!(parse(&newer).unwrap_err().kind(), Kind::Corrupt);
        // A hostile length does not allocate: it is only compared.
        assert_eq!(parse(&file(1, u64::MAX, b"abc")).unwrap_err().kind(), Kind::Corrupt);
    }
}
