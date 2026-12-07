//! Challenge data inside the challenge text: the way HHD 1.3 delivered
//! chipTAN flicker data before "Challenge HHD_UC" was an element of its own.
//!
//! The text starts with the marker `CHLGUC`, a four-digit length and that
//! many characters of challenge data, followed by the marker `CHLGTEXT` and
//! the text to show. Which banks still send it with `HKTAN` 6 or 7 is not
//! known; python-fints and libfintx read it. The library hands the text over
//! as the bank sent it ([`TanPrompt::text`](super::TanPrompt::text)); this
//! helper splits it where an application finds the marker.

/// The marker in front of the challenge data.
const DATA_MARKER: &str = "CHLGUC";
/// The marker in front of the text to show.
const TEXT_MARKER: &str = "CHLGTEXT";
/// The digits of the length field.
const LENGTH_DIGITS: usize = 4;

/// A challenge text that carries challenge data in front of the text to
/// show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EmbeddedChallenge<'a> {
    data: &'a str,
    text: &'a str,
}

impl<'a> EmbeddedChallenge<'a> {
    /// Splits `text` into the challenge data and the text to show; `None`
    /// for a text that does not start with the markers in that shape (the
    /// usual case: show it as it is). Never panics.
    pub fn split(text: &'a str) -> Option<Self> {
        let rest = text.strip_prefix(DATA_MARKER)?;
        let length = rest.get(..LENGTH_DIGITS).filter(|digits| digits.bytes().all(|byte| byte.is_ascii_digit()))?;
        let length: usize = length.parse().ok()?;
        let rest = rest.get(LENGTH_DIGITS..)?;
        let data = rest.get(..length)?;
        let shown = rest.get(length..)?.trim_start().strip_prefix(TEXT_MARKER)?;
        Some(Self { data, text: shown.trim_start() })
    }

    /// The challenge data, for example the flicker data of chipTAN.
    pub fn data(&self) -> &'a str {
        self.data
    }

    /// The text to show the user.
    pub fn text(&self) -> &'a str {
        self.text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_data_and_text_at_the_markers() {
        let split = EmbeddedChallenge::split("CHLGUC0012290888134473CHLGTEXT Bitte TAN eingeben").unwrap();
        assert_eq!(split.data(), "290888134473");
        assert_eq!(split.text(), "Bitte TAN eingeben");
    }

    #[test]
    fn a_text_of_another_shape_is_left_alone() {
        for text in [
            "Bitte geben Sie die TAN ein.",
            "CHLGUC",
            "CHLGUC12x4abcCHLGTEXT x",
            "CHLGUC0010abcCHLGTEXT x",
            "CHLGUC0003abc Bitte",
            "CHLGUC0002äbCHLGTEXT x",
        ] {
            assert_eq!(EmbeddedChallenge::split(text), None, "{text}");
        }
    }
}
