//! Telling the formats apart by looking at a document.
//!
//! FinTS says which format a document has, so a client rarely needs this.
//! It is for documents from elsewhere: a file the user imports, or a
//! payload whose format tag a bank got wrong. Detection is a *hint* derived
//! from the first kilobytes; the reader it leads to still validates.

#[cfg(feature = "xml")]
use crate::iso20022::Schema;

/// How much of a document detection looks at.
const WINDOW: usize = 64 * 1024;
#[cfg(all(test, feature = "xml"))]
use crate::xml::MAX_PROLOGUE_EVENTS;

/// What a document looks like.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Format {
    /// SWIFT MT940: a customer statement (booked transactions).
    Mt940,
    /// SWIFT MT942: an interim transaction report (pending transactions).
    Mt942,
    /// SWIFT MT 535: a statement of holdings (securities, [`crate::mt535`]).
    Mt535,
    /// SWIFT MT 536: a statement of transactions (securities,
    /// [`crate::mt536`]).
    Mt536,
    /// An ISO 20022 document of a schema this crate knows.
    #[cfg(feature = "xml")]
    Iso20022(Schema),
    /// XML of another kind, or of a schema this crate does not know.
    Xml,
}

/// Looks at the beginning of `document` and says what it seems to be;
/// `None` if it looks like none of the formats.
///
/// Bounded: at most the first 64 KiB are examined, whatever the size of the
/// document.
pub fn detect(document: &[u8]) -> Option<Format> {
    let window = document.get(..WINDOW).unwrap_or(document);
    let start = window.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(window);
    // Banks wrap MT messages in blank lines, and separate them with `-`.
    let first = start.iter().position(|byte| !byte.is_ascii_whitespace() && *byte != b'-')?;
    let mut body = start.get(first..)?;
    // A SWIFT envelope (`{1:…}{2:…}{4:`) of an exported file.
    if body.starts_with(b"{1:") {
        let text = body.windows(3).position(|window| window == b"{4:")?;
        let rest = body.get(text..)?.get(3..)?;
        body = rest.get(rest.iter().position(|byte| !byte.is_ascii_whitespace())?..)?;
    }
    if body.starts_with(b"<") {
        return Some(xml(body));
    }
    if body.starts_with(b":20:") {
        return Some(swift(body));
    }
    if body.starts_with(b":16R:GENL") {
        return securities(body);
    }
    None
}

/// An MT 5xx message starts with its general information (`:16R:GENL`); a
/// statement of holdings dates it (`:98a::STAT//`), a statement of
/// transactions names its period (`:69a::STAT//`) [Datenformate C.4, C.5].
/// Other MT 5xx messages (orders, notices, settlements) are not guessed.
fn securities(body: &[u8]) -> Option<Format> {
    let end = body.windows(9).position(|window| window == b":16S:GENL").unwrap_or(body.len());
    let general = body.get(..end)?;
    let has = |tag: &[u8]| general.windows(tag.len()).any(|window| window == tag);
    if has(b":69A::STAT//") || has(b":69B::STAT//") {
        Some(Format::Mt536)
    } else if has(b":98A::STAT//") || has(b":98C::STAT//") {
        Some(Format::Mt535)
    } else {
        None
    }
}

/// An MT942 has a floor limit (`:34F:`) and no opening balance; an MT940
/// has an opening balance (`:60F:` or `:60M:`) before its first entry.
fn swift(body: &[u8]) -> Format {
    let position = |tag: &[u8]| body.windows(tag.len()).position(|window| window == tag);
    let opening = position(b":60F:").or_else(|| position(b":60M:"));
    match (position(b":34F:"), opening) {
        (Some(floor), Some(opening)) if floor < opening => Format::Mt942,
        (Some(_), None) => Format::Mt942,
        _ => Format::Mt940,
    }
}

#[cfg(not(feature = "xml"))]
fn xml(_body: &[u8]) -> Format {
    Format::Xml
}

/// Reads up to the root element with the readers' own XML reader and looks
/// at its namespace.
#[cfg(feature = "xml")]
fn xml(body: &[u8]) -> Format {
    let mut reader = crate::xml::Reader::new(body, &crate::Limits::default());
    match reader.root() {
        Ok(crate::xml::Root { schema: Some(schema), .. }) => Format::Iso20022(schema),
        _ => Format::Xml,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swift_statements_and_interim_reports_are_told_apart() {
        let mt940 = b"\r\n:20:STARTUMS\r\n:25:10010010/1234567\r\n:28C:5/1\r\n:60F:C261117EUR100,00\r\n:61:2611181118DR12,50NTRFNONREF\r\n";
        assert_eq!(detect(mt940), Some(Format::Mt940));
        let mt942 = b":20:STARTDISPE\r\n:25:10010010/1234567\r\n:28C:0/1\r\n:34F:EURD0,00\r\n:13D:2611181200+0100\r\n:61:2611181118DR12,50NTRFNONREF\r\n";
        assert_eq!(detect(mt942), Some(Format::Mt942));
        // Several messages in one document, separated by `-`.
        assert_eq!(detect(b"-\r\n:20:STARTUMS\r\n:60M:C261117EUR1,00\r\n"), Some(Format::Mt940));
        // Too little to tell: the more common one.
        assert_eq!(detect(b":20:X"), Some(Format::Mt940));
        // In a SWIFT envelope, as exported files have it.
        assert_eq!(
            detect(b"{1:F01BANKDEFFAXXX0000000000}{2:I940BANKDEFFXXXXN}{4:\r\n:20:X\r\n-}"),
            Some(Format::Mt940)
        );
        assert_eq!(detect(b"{1:F01BANKDEFFAXXX0000000000}"), None);
    }

    #[test]
    fn securities_statements_are_told_apart_by_their_statement_date_or_period() {
        let mt535 = b"\r\n:16R:GENL\r\n:28E:1/ONLY\r\n:98A::STAT//20261203\r\n:16S:GENL\r\n:16R:FIN\r\n";
        assert_eq!(detect(mt535), Some(Format::Mt535));
        let mt536 = b":16R:GENL\r\n:98A::PREP//20261201\r\n:69A::STAT//20261101/20261130\r\n:16S:GENL\r\n-";
        assert_eq!(detect(mt536), Some(Format::Mt536));
        // An order (MT 502) has neither: not guessed.
        assert_eq!(detect(b":16R:GENL\r\n:20C::SEME//A\r\n:23G:NEWM\r\n:16S:GENL\r\n:16R:ORDRDET\r\n"), None);
        // A tag after the general information does not count.
        assert_eq!(detect(b":16R:GENL\r\n:16S:GENL\r\n:98A::STAT//20261203\r\n"), None);
    }

    #[test]
    fn other_content_is_not_guessed() {
        for other in
            [&b""[..], b"   \r\n", b"%PDF-1.7", b"Buchungstag;Betrag", b"{\"json\": true}", b":25:no reference first"]
        {
            assert_eq!(detect(other), None, "{:?}", String::from_utf8_lossy(other));
        }
    }

    #[cfg(feature = "xml")]
    #[test]
    fn iso_20022_documents_are_recognised_by_the_namespace_of_their_root() {
        let schema = |name: &str| Format::Iso20022(Schema::parse(name).unwrap());
        let camt = br#"<?xml version="1.0" encoding="UTF-8"?>
            <!-- from a bank -->
            <Document xmlns="urn:iso:std:iso:20022:tech:xsd:camt.052.001.08" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">
              <BkToCstmrAcctRpt/></Document>"#;
        assert_eq!(detect(camt), Some(schema("camt.052.001.08")));
        let prefixed =
            br#"<ns2:Document xmlns:ns2="urn:iso:std:iso:20022:tech:xsd:pain.002.001.03" xmlns="urn:other"/>"#;
        assert_eq!(detect(prefixed), Some(schema("pain.002.001.03")));
        let with_bom = "\u{feff}<Document xmlns='urn:iso:std:iso:20022:tech:xsd:pain.001.001.09'>".as_bytes().to_vec();
        assert_eq!(detect(&with_bom), Some(schema("pain.001.001.09")));
    }

    #[cfg(feature = "xml")]
    #[test]
    fn unknown_or_broken_xml_is_only_xml() {
        for other in [
            &br#"<html><body>Wartungsarbeiten</body></html>"#[..],
            br#"<Document xmlns="urn:iso:std:iso:20022:tech:xsd:pacs.008.001.08"/>"#,
            br#"<Document>"#,
            br#"<Document xmlns="urn:iso:std:iso:20022:tech:xsd:camt.052.001.08"#,
            b"<",
            b"<?xml version='1.0'?>",
        ] {
            assert_eq!(detect(other), Some(Format::Xml), "{:?}", String::from_utf8_lossy(other));
        }
    }

    #[cfg(feature = "xml")]
    #[test]
    fn detection_looks_at_a_bounded_prefix_only() {
        // A root element beyond the window is not searched for.
        let mut late = vec![b' '; WINDOW];
        late.extend_from_slice(br#"<Document xmlns="urn:iso:std:iso:20022:tech:xsd:camt.052.001.08"/>"#);
        assert_eq!(detect(&late), None);
        // Neither is one behind an endless prologue.
        let mut comments = b"<?xml version='1.0'?>".to_vec();
        for _ in 0..MAX_PROLOGUE_EVENTS {
            comments.extend_from_slice(b"<!--x-->");
        }
        comments.extend_from_slice(br#"<Document xmlns="urn:iso:std:iso:20022:tech:xsd:camt.052.001.08"/>"#);
        assert_eq!(detect(&comments), Some(Format::Xml));
    }
}
