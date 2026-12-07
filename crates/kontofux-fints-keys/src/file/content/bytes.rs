//! The bytes of the sections: lengths, key names and texts, written into a
//! buffer of secrets (read with [`crate::file::reader::Reader`]).

use kontofux_fints::rah::KeyId;
use zeroize::Zeroizing;

use crate::file::params::KeyFileError;

pub(super) fn put_id(out: &mut Vec<u8>, id: KeyId) {
    out.extend_from_slice(&id.number().to_be_bytes());
    out.extend_from_slice(&id.version().to_be_bytes());
}

pub(super) fn put_short(out: &mut Vec<u8>, text: &[u8]) -> Result<(), KeyFileError> {
    out.push(u8::try_from(text.len()).map_err(|_| KeyFileError::Corrupt)?);
    out.extend_from_slice(text);
    Ok(())
}

/// Appends a section. The body may hold a private key: `out` is erased
/// when dropped, and reserving first keeps it from moving the bytes
/// written so far to a new allocation and leaving them behind in the old.
pub(super) fn section(out: &mut Zeroizing<Vec<u8>>, tag: u8, body: &[u8]) -> Result<(), KeyFileError> {
    let length = u32::try_from(body.len()).map_err(|_| KeyFileError::TooLarge)?;
    grow(out, body.len().checked_add(5).ok_or(KeyFileError::TooLarge)?);
    out.push(tag);
    out.extend_from_slice(&length.to_be_bytes());
    out.extend_from_slice(body);
    Ok(())
}

/// Makes room for `additional` bytes in a buffer of secrets: moves its
/// content to a new, larger allocation by hand and erases the old one,
/// which `Vec`'s own growth would leave behind as it is.
fn grow(out: &mut Zeroizing<Vec<u8>>, additional: usize) {
    if out.spare_capacity_mut().len() >= additional {
        return;
    }
    // A capacity only: a size that cannot be reached fails in the allocator.
    let capacity = out.len().saturating_add(additional).max(out.capacity().saturating_mul(2));
    let mut larger = Zeroizing::new(Vec::with_capacity(capacity));
    larger.extend_from_slice(out);
    *out = larger;
}
