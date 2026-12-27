//! The persistent form of a prepared order ([`PreparedOrder::to_bytes`](super::PreparedOrder::to_bytes)):
//! a versioned envelope around tagged fields, read as untrusted input.
//!
//! ```text
//! "KFPO"  format: u16  length: u32  { tag: u8  length: u32  bytes }*  crc: u32
//! ```
//!
//! Integers are big-endian; the CRC-32 (IEEE 802.3) covers everything
//! before it, so that a changed byte (a digit of an amount) is refused
//! instead of read as another valid order. A field holds text, a number or
//! fields of its own (one level per value: transfer, account, schedule).
//! Reading is strict: the whole value is bounded ([`MAX_LEN`]), so is the
//! number of fields of each value ([`MAX_FIELDS`]), every length is checked
//! against the input that is really there before anything is copied, and an
//! unknown or repeated tag is refused, because a value this version does
//! not fully understand cannot be submitted as exactly what was shown.

mod exemption;
mod held;
mod recipe;
mod returned;
mod trusted;

use kontofux_fints::limits::{LimitExceeded, LimitKind};
use kontofux_fints::state::StateError;

pub(super) use self::recipe::{decode, encode};

const MAGIC: &[u8; 4] = b"KFPO";

/// The format written and read by this version. The library is not
/// released yet: other formats are refused (`TooNew` for a newer one).
/// Format 2: a batch without end-to-end ids is written
/// with generated ones, so an order kept in format 1 would read back as
/// another document. Format 3: orders on held orders (deletions,
/// suspensions, dated changes) and orders without a document of their own.
const FORMAT: u16 = 3;

/// The largest value read: a batch at the bank's usual maximum of
/// transactions needs a fraction of it.
pub(super) const MAX_LEN: usize = 16 * 1024 * 1024;

/// The most fields one value may have (a batch has one per transaction).
const MAX_FIELDS: usize = 100_000;

/// Magic, format and body length.
const HEADER_LEN: usize = 10;

/// What a value that cannot be read is.
fn corrupt() -> StateError {
    StateError::Corrupt
}

/// Writes fields.
#[derive(Default)]
pub(super) struct Writer {
    out: Vec<u8>,
}

impl Writer {
    pub(super) fn new() -> Self {
        Self::default()
    }

    /// `bytes` under `tag`.
    pub(super) fn bytes(&mut self, tag: u8, bytes: &[u8]) -> &mut Self {
        self.out.push(tag);
        // A field never exceeds `MAX_LEN` of an order that can be prepared;
        // a larger one is written with a length that cannot be read back.
        self.out.extend_from_slice(&u32::try_from(bytes.len()).unwrap_or(u32::MAX).to_be_bytes());
        self.out.extend_from_slice(bytes);
        self
    }

    pub(super) fn text(&mut self, tag: u8, text: &str) -> &mut Self {
        self.bytes(tag, text.as_bytes())
    }

    /// `text` under `tag` if there is one.
    pub(super) fn optional(&mut self, tag: u8, text: Option<&str>) -> &mut Self {
        match text {
            Some(text) => self.text(tag, text),
            None => self,
        }
    }

    /// The fields `value` writes, nested under `tag`.
    pub(super) fn nested(&mut self, tag: u8, value: impl FnOnce(&mut Writer)) -> &mut Self {
        let mut inner = Writer::new();
        value(&mut inner);
        self.bytes(tag, &inner.out)
    }

    /// A set flag, as an empty field; nothing for an unset one.
    pub(super) fn flag(&mut self, tag: u8, set: bool) -> &mut Self {
        match set {
            true => self.bytes(tag, &[]),
            false => self,
        }
    }

    pub(super) fn finish(self) -> Vec<u8> {
        self.out
    }
}

/// The fields of one value, read and checked for unknown and repeated tags.
pub(super) struct Reader<'a> {
    fields: Vec<(u8, &'a [u8])>,
}

impl<'a> Reader<'a> {
    /// Reads the fields of `input`; only the tags in `known` are allowed,
    /// and only those in `repeated` more than once.
    pub(super) fn read(mut input: &'a [u8], known: &[u8], repeated: &[u8]) -> Result<Self, StateError> {
        let mut fields: Vec<(u8, &'a [u8])> = Vec::new();
        while let Some((&tag, rest)) = input.split_first() {
            let (length, rest) = rest.split_first_chunk::<4>().ok_or(StateError::Truncated)?;
            let length = usize::try_from(u32::from_be_bytes(*length)).map_err(|_| StateError::Truncated)?;
            let (value, rest) = rest.split_at_checked(length).ok_or(StateError::Truncated)?;
            let again = fields.iter().any(|(seen, _)| *seen == tag);
            if !known.contains(&tag) || (again && !repeated.contains(&tag)) {
                return Err(corrupt());
            }
            if fields.len() >= MAX_FIELDS {
                return Err(limit(LimitKind::StateSections, MAX_FIELDS));
            }
            fields.push((tag, value));
            input = rest;
        }
        Ok(Self { fields })
    }

    pub(super) fn bytes(&self, tag: u8) -> Option<&'a [u8]> {
        self.fields.iter().find(|(seen, _)| *seen == tag).map(|(_, value)| *value)
    }

    /// Every field under `tag`, in order.
    pub(super) fn all(&self, tag: u8) -> impl Iterator<Item = &'a [u8]> + '_ {
        self.fields.iter().filter(move |(seen, _)| *seen == tag).map(|(_, value)| *value)
    }

    pub(super) fn text(&self, tag: u8) -> Result<Option<&'a str>, StateError> {
        self.bytes(tag).map(|bytes| std::str::from_utf8(bytes).map_err(|_| corrupt())).transpose()
    }

    pub(super) fn required_text(&self, tag: u8) -> Result<&'a str, StateError> {
        self.text(tag)?.ok_or_else(corrupt)
    }

    pub(super) fn required(&self, tag: u8) -> Result<&'a [u8], StateError> {
        self.bytes(tag).ok_or_else(corrupt)
    }

    pub(super) fn flag(&self, tag: u8) -> Result<bool, StateError> {
        match self.bytes(tag) {
            None => Ok(false),
            Some([]) => Ok(true),
            Some(_) => Err(corrupt()),
        }
    }
}

/// Wraps `body` in the envelope.
pub(super) fn seal(body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len().saturating_add(HEADER_LEN + 4));
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&FORMAT.to_be_bytes());
    // An order that can be prepared stays far below `u32::MAX`; a larger
    // one gets a length that cannot be read back, never a wrapped one.
    out.extend_from_slice(&u32::try_from(body.len()).unwrap_or(u32::MAX).to_be_bytes());
    out.extend_from_slice(body);
    let crc = crc32(&out);
    out.extend_from_slice(&crc.to_be_bytes());
    out
}

/// The body of an envelope, after every check of the envelope itself.
pub(super) fn open(whole: &[u8]) -> Result<&[u8], StateError> {
    if whole.len() > MAX_LEN {
        return Err(limit(LimitKind::StateLen, MAX_LEN));
    }
    let (magic, rest) = whole.split_first_chunk::<4>().ok_or(StateError::Truncated)?;
    if magic != MAGIC {
        return Err(StateError::NotRecognised);
    }
    let (format, rest) = rest.split_first_chunk::<2>().ok_or(StateError::Truncated)?;
    match u16::from_be_bytes(*format) {
        FORMAT => {}
        found if found > FORMAT => return Err(StateError::TooNew { found, supported: FORMAT }),
        _ => return Err(StateError::NotRecognised),
    }
    let (length, rest) = rest.split_first_chunk::<4>().ok_or(StateError::Truncated)?;
    let length = usize::try_from(u32::from_be_bytes(*length)).map_err(|_| StateError::Truncated)?;
    let (body, rest) = rest.split_at_checked(length).ok_or(StateError::Truncated)?;
    let crc: [u8; 4] = rest.try_into().map_err(|_| if rest.len() < 4 { StateError::Truncated } else { corrupt() })?;
    let covered = whole.get(..whole.len().saturating_sub(4)).ok_or(StateError::Truncated)?;
    match crc32(covered) == u32::from_be_bytes(crc) {
        true => Ok(body),
        false => Err(corrupt()),
    }
}

fn limit(kind: LimitKind, max: usize) -> StateError {
    StateError::Limit(LimitExceeded::new(kind, u64::try_from(max).unwrap_or(u64::MAX)))
}

/// CRC-32 (IEEE 802.3, reflected, polynomial 0xEDB88320), bit by bit: a
/// prepared order is read once, so a table would buy nothing.
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_checksum_is_crc32() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn an_envelope_opens_to_its_body_and_refuses_any_change() {
        let sealed = seal(b"body");
        assert_eq!(open(&sealed).unwrap(), b"body");
        for position in 0..sealed.len() {
            let mut changed = sealed.clone();
            changed[position] ^= 0x01;
            assert!(open(&changed).is_err(), "byte {position}");
        }
        for cut in 0..sealed.len() {
            assert!(open(&sealed[..cut]).is_err(), "cut at {cut}");
        }
        let mut longer = sealed.clone();
        longer.push(0);
        assert!(open(&longer).is_err());
    }

    #[test]
    fn another_format_is_refused_by_name() {
        let mut newer = seal(b"");
        newer[5] = 4;
        let crc = crc32(&newer[..newer.len() - 4]);
        let end = newer.len() - 4;
        newer[end..].copy_from_slice(&crc.to_be_bytes());
        assert!(matches!(open(&newer), Err(StateError::TooNew { found: 4, supported: 3 })));
        assert!(matches!(open(b"HBCI\0\x01\0\0\0\0"), Err(StateError::NotRecognised)));
        let mut older = seal(b"");
        older[5] = 2;
        let end = older.len() - 4;
        let crc = crc32(&older[..end]);
        older[end..].copy_from_slice(&crc.to_be_bytes());
        assert!(matches!(open(&older), Err(StateError::NotRecognised)), "format 2 is not read: no migration");
        assert!(matches!(open(&vec![0; MAX_LEN + 1]), Err(StateError::Limit(_))));
    }

    #[test]
    fn fields_are_read_back_strictly() {
        let mut writer = Writer::new();
        writer.text(1, "eins").flag(2, true).flag(3, false).text(4, "a").text(4, "b");
        writer.nested(5, |inner| {
            inner.optional(1, Some("innen")).optional(2, None);
        });
        let bytes = writer.finish();
        let reader = Reader::read(&bytes, &[1, 2, 3, 4, 5], &[4]).unwrap();
        assert_eq!(reader.required_text(1).unwrap(), "eins");
        assert!(reader.flag(2).unwrap() && !reader.flag(3).unwrap());
        assert_eq!(reader.all(4).collect::<Vec<_>>(), [b"a", b"b"]);
        let inner = Reader::read(reader.required(5).unwrap(), &[1, 2], &[]).unwrap();
        assert_eq!((inner.text(1).unwrap(), inner.text(2).unwrap()), (Some("innen"), None));

        assert!(Reader::read(&bytes, &[1, 2, 3, 5], &[4]).is_err(), "an unknown tag");
        assert!(Reader::read(&bytes, &[1, 2, 3, 4, 5], &[]).is_err(), "a repeated tag");
        assert!(matches!(Reader::read(&bytes[..bytes.len() - 1], &[1, 2, 3, 4, 5], &[4]), Err(StateError::Truncated)));
        assert!(Reader::read(&[1, 0, 0, 0, 1, 0xFF], &[1], &[]).unwrap().text(1).is_err(), "not UTF-8");
        assert!(Reader::read(&[2, 0, 0, 0, 1, 0], &[2], &[]).unwrap().flag(2).is_err(), "a flag with a value");
    }
}
