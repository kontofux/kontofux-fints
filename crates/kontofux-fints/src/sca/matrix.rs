//! The image of a photoTAN challenge, read from the bytes of "Challenge
//! HHD_UC".
//!
//! [PINTAN D "Challenge HHD_UC"] defines the element as one opaque binary
//! value; how a bank packs an image into it is described in a document of
//! Die Deutsche Kreditwirtschaft that is not public. The library therefore
//! hands the element over unaltered ([`TanPrompt::hhd_uc`](super::TanPrompt::hhd_uc))
//! and offers this helper for the container banks are known to use for
//! photoTAN and QR codes (docs/RESEARCH.md, a de-facto format, [S]):
//!
//! ```text
//! u16 big endian   length of the MIME type
//! bytes            the MIME type, for example "image/png"
//! u16 big endian   length of the image
//! bytes            the image
//! ```
//!
//! A stated image length that disagrees with the bytes there are is not
//! trusted: the image is everything after the length field, as other
//! implementations read it (hbci4java `MatrixCode`), and
//! [`MatrixCode::length_as_stated`] says so. Bytes without a MIME type of
//! the form `type/subtype` in front, such as the data of a chipTAN flicker
//! code, are not a matrix code.
//!
//! The chipTAN flicker data ("Challenge HHD_UC" of a chipTAN method) are
//! handed over uninterpreted: their layout (HHD 1.3, 1.4 and bank dialects)
//! is specified in documents of Die Deutsche Kreditwirtschaft that this
//! library does not have, and a flicker code is drawn by the application
//! anyway.

use std::fmt;

/// The longest MIME type accepted, in bytes (RFC 6838 restricts type and
/// subtype to 127 characters each).
const MAX_MIME_LEN: usize = 255;

/// A photoTAN or QR-code image the bank sent in "Challenge HHD_UC".
///
/// The image is untrusted input for whatever decodes it. It may encode the
/// payment: `Debug` shows the MIME type and the size only.
#[derive(Clone, PartialEq, Eq)]
pub struct MatrixCode {
    mime_type: String,
    image: Vec<u8>,
    length_as_stated: bool,
}

impl MatrixCode {
    /// Reads the de-facto photoTAN container from the bytes of "Challenge
    /// HHD_UC" ([`TanPrompt::hhd_uc`](super::TanPrompt::hhd_uc)).
    ///
    /// `None` when the bytes are not such a container: a MIME type length
    /// that does not fit, a MIME type that is not printable ASCII of the
    /// form `type/subtype`, no image length field or an empty image. An
    /// image length that disagrees with the rest is not trusted: the image
    /// is the rest ([`Self::length_as_stated`] is `false`). Never panics;
    /// the work is linear in the input.
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let (mime_type, rest) = prefixed(bytes)?;
        if !is_mime_type(mime_type) {
            return None;
        }
        let (length, image) = rest.split_first_chunk::<2>()?;
        let length_as_stated = usize::from(u16::from_be_bytes(*length)) == image.len();
        if image.is_empty() {
            return None;
        }
        let mime_type = std::str::from_utf8(mime_type).ok()?.to_owned();
        Some(Self { mime_type, image: image.to_vec(), length_as_stated })
    }

    /// Whether the image length field matched the bytes that followed it.
    /// `false` for a container whose stated length was too short or too
    /// long; the image is then everything after the field, which may be
    /// worth a note in a log if it does not display.
    pub fn length_as_stated(&self) -> bool {
        self.length_as_stated
    }

    /// The MIME type the bank states, for example `image/png`.
    pub fn mime_type(&self) -> &str {
        &self.mime_type
    }

    /// The image file.
    pub fn image(&self) -> &[u8] {
        &self.image
    }
}

/// A value with a big-endian 16-bit length in front, and what follows it.
fn prefixed(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    let (length, rest) = bytes.split_first_chunk::<2>()?;
    let length = usize::from(u16::from_be_bytes(*length));
    (length <= rest.len()).then(|| rest.split_at(length))
}

/// `type/subtype` in printable ASCII, without spaces.
fn is_mime_type(bytes: &[u8]) -> bool {
    let printable = bytes.iter().all(|byte| byte.is_ascii_graphic());
    let parts = bytes.iter().filter(|byte| **byte == b'/').count() == 1;
    let edges = bytes.first() != Some(&b'/') && bytes.last() != Some(&b'/');
    (1..=MAX_MIME_LEN).contains(&bytes.len()) && printable && parts && edges
}

impl fmt::Debug for MatrixCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MatrixCode").field("mime_type", &self.mime_type).field("len", &self.image.len()).finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn container(mime_type: &[u8], image: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::new();
        for part in [mime_type, image] {
            bytes.extend(u16::try_from(part.len()).unwrap().to_be_bytes());
            bytes.extend(part);
        }
        bytes
    }

    #[test]
    fn reads_mime_type_and_image() {
        let code = MatrixCode::decode(&container(b"image/png", b"\x89PNG data")).unwrap();
        assert_eq!((code.mime_type(), code.image()), ("image/png", &b"\x89PNG data"[..]));
        assert_eq!(format!("{code:?}"), "MatrixCode { mime_type: \"image/png\", len: 9 }");
    }

    #[test]
    fn refuses_bytes_of_another_shape() {
        let good = container(b"image/png", b"img");
        let cases: Vec<Vec<u8>> = vec![
            Vec::new(),
            vec![0x00],
            // A chipTAN flicker code: the first length runs past the end.
            vec![0x0F, 0x04, 0x87, 0x11],
            good[..11].to_vec(),
            container(b"image/png", b""),
            container(b"", b"img"),
            container(b"imagepng", b"img"),
            container(b"image/p ng", b"img"),
            container(b"/png", b"img"),
            container("bild/ä".as_bytes(), b"img"),
        ];
        for bytes in cases {
            assert_eq!(MatrixCode::decode(&bytes), None, "{bytes:?}");
        }
    }

    #[test]
    fn the_largest_lengths_are_read_without_trouble() {
        let image = vec![0xAB; usize::from(u16::MAX)];
        let code = MatrixCode::decode(&container(b"image/png", &image)).unwrap();
        assert_eq!(code.image().len(), usize::from(u16::MAX));
        assert!(code.length_as_stated());
    }

    #[test]
    fn an_image_length_that_disagrees_takes_the_rest_as_the_image() {
        // Other implementations ignore the stated length.
        let good = container(b"image/png", b"img");
        for (bytes, image) in [(good[..good.len() - 1].to_vec(), &b"im"[..]), ([good, vec![0]].concat(), &b"img\0"[..])]
        {
            let code = MatrixCode::decode(&bytes).unwrap();
            assert_eq!(code.image(), image);
            assert!(!code.length_as_stated());
        }
    }
}
