//! Messages as text for traces (docs/ARCHITECTURE.md §15.3).
//!
//! The signature tail (`HNSHA`) is shown by its structure only: rendering
//! decodes no PIN or TAN, so a trace of a request leaves no copy of them in
//! memory that is not erased.

use crate::compat::{Conformance, Deviations};
use crate::limits::Limits;
use crate::v3::segment::security::{HnshaV2, HnvsdV1};
use crate::v3::segment::{DecodeCx, HirmgV2, HirmsV2, Segment, registry};
use crate::v3::wire::{self, RawSegment, RawValue};

/// Renders a message for a trace at
/// [`TraceLevel::Redacted`](crate::trace::TraceLevel::Redacted): one line
/// per segment, the segments inside `HNVSD` indented below it, every
/// segment this crate implements through its redacting `Debug` (the
/// signature tail with PIN and TAN is not decoded at all; fields marked
/// `personal`, such as ids, IBANs, names and payloads, are replaced by
/// `<personal>`), any other segment as its head and size.
///
/// Never fails: bytes that are no message render as their size, a segment
/// that cannot be decoded as its head and size. Deviations are tolerated
/// and not reported here.
pub fn render(bytes: &[u8], limits: &Limits) -> String {
    let Ok(outer) = wire::parse(bytes, limits, &mut Deviations::within(limits)) else {
        return format!("<{} bytes, not a FinTS message>", bytes.len());
    };
    let mut lines = Vec::with_capacity(outer.len());
    for segment in outer.segments() {
        lines.push(line(&segment));
        if let Some(inner) = envelope_content(&segment) {
            match wire::parse(inner, limits, &mut Deviations::within(limits)) {
                Ok(inner) => lines.extend(inner.segments().map(|segment| format!("  {}", line(&segment)))),
                Err(_) => lines.push(format!("  <{} bytes, not FinTS segments>", inner.len())),
            }
        }
    }
    lines.join("\n")
}

/// The data of an `HNVSD`, which holds the segments of the message.
fn envelope_content<'a>(segment: &RawSegment<'_, 'a>) -> Option<&'a [u8]> {
    if segment.head().id != HnvsdV1::ID {
        return None;
    }
    match segment.de(2) {
        Some(RawValue::Binary(bytes)) => Some(*bytes),
        _ => None,
    }
}

/// The signature tail, by the presence of its secrets only: PIN and TAN
/// ("Benutzerdefinierte Signatur", DE 4, PINTAN B.9.7) are never decoded
/// into a string for a trace.
fn signature_tail(segment: &RawSegment<'_, '_>) -> String {
    let secret = |group_element| match segment.ge(USER_SIGNATURE, group_element) {
        Some(_) => r#""<secret>""#,
        None => "None",
    };
    format!("<signature tail, pin: {}, tan: {}>", secret(1), secret(2))
}

/// The position of "Benutzerdefinierte Signatur" in `HNSHA` (HBCI B.5.2).
const USER_SIGNATURE: u16 = 4;

/// One segment: its head and its redacted content.
fn line(segment: &RawSegment<'_, '_>) -> String {
    let head = segment.head();
    let mut label = format!("{}:{}:{}", head.id, head.number, head.version);
    if let Some(reference) = head.reference {
        label.push_str(&format!(":{reference}"));
    }
    if head.id == HnvsdV1::ID {
        return format!("{label} <encrypted data, {} bytes>", segment.as_bytes().len());
    }
    if head.id == HnshaV2::ID {
        return format!("{label} {}", signature_tail(segment));
    }
    let mut deviations = Deviations::new();
    let mut cx = DecodeCx::new(Conformance::Tolerant, &mut deviations);
    let size = segment.as_bytes().len();
    match registry::describe(segment, &mut cx) {
        Some(Ok(text)) if [HirmgV2::ID, HirmsV2::ID].contains(&head.id) => {
            format!("{label} {text}{}", code_parameters(segment))
        }
        Some(Ok(text)) => format!("{label} {text}"),
        Some(Err(_)) => format!("{label} <undecodable, {size} bytes: {}>", shape(segment)),
        None => format!("{label} <unknown, {size} bytes: {}>", shape(segment)),
    }
}

/// A value shown in clear in a trace: a code, a version, a count (at most
/// four digits) or a yes/no flag. Longer numbers (account numbers, bank
/// codes, amounts) and every text are personal or may be: shown by their
/// length only.
fn code_like(bytes: &[u8]) -> bool {
    let digits = !bytes.is_empty() && bytes.len() <= 4 && bytes.iter().all(u8::is_ascii_digit);
    digits || bytes == b"J" || bytes == b"N"
}

/// One value of a segment the trace cannot decode: in clear if it is
/// [`code_like`], otherwise its kind and length.
fn shown(value: Option<&RawValue<'_>>) -> String {
    match value {
        None => String::new(),
        Some(RawValue::Text(bytes)) if code_like(bytes) => String::from_utf8_lossy(bytes).into_owned(),
        Some(RawValue::Text(bytes)) => format!("an{}", bytes.len()),
        Some(RawValue::Binary(bytes)) => format!("bin{}", bytes.len()),
    }
}

/// The structure of a segment the library does not decode:
/// its data elements separated by `+`, group elements by `:`, codes in
/// clear and every other value by kind and length, so that a redacted trace
/// of a real bank shows what the bank sent without its personal data.
fn shape(segment: &RawSegment<'_, '_>) -> String {
    let elements = (2..=segment.element_count()).map(|element| {
        let groups = segment.group_count(element).max(1);
        (1..=groups).map(|group| shown(segment.ge(element, group))).collect::<Vec<_>>().join(":")
    });
    elements.collect::<Vec<_>>().join("+")
}

/// The code-like parameters of return codes (the methods of 3920, a
/// segment number), which the redacting `Debug` shows by length only: ` <parameters 3920: 942, 946>`
/// per code that has any. Group element 1 is the code,
/// 4 to 13 the parameters [Formals G "Rückmeldung"].
fn code_parameters(segment: &RawSegment<'_, '_>) -> String {
    let mut shown = String::new();
    for element in 2..=segment.element_count() {
        let parameters: Vec<String> = (4..=13)
            .filter_map(|group| segment.ge(element, group))
            .filter(|value| code_like(value.as_bytes()))
            .map(|value| String::from_utf8_lossy(value.as_bytes()).into_owned())
            .collect();
        if let (false, Some(code)) = (parameters.is_empty(), segment.ge(element, 1)) {
            let code = String::from_utf8_lossy(code.as_bytes());
            shown.push_str(&format!(" <parameters {code}: {}>", parameters.join(", ")));
        }
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    const SYNC: &[u8] =
        include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/vectors/dialogs/sync/01-sync.request.fints"));

    #[test]
    fn a_rendered_message_shows_structure_but_no_secrets_or_identifiers() {
        let text = render(SYNC, &Limits::default());
        let heads: Vec<_> = text.lines().map(|line| line.split(' ').next().unwrap_or_default()).collect();
        assert_eq!(heads, ["HNHBK:1:3", "HNVSK:998:3", "HNVSD:999:1", "", "", "", "", "", "HNHBS:7:1"], "{text}");
        assert!(text.contains("HksynV3 { mode: NewSystemId }"), "{text}");
        assert!(!text.contains("testuser"), "{text}");
        let signature = text.lines().find(|line| line.contains("HNSHA")).unwrap_or_default();
        assert!(signature.contains(r#"pin: "<secret>""#) && !signature.contains("12345"), "{signature}");
    }

    #[test]
    fn the_product_registration_is_not_rendered() {
        // [Formals C.3.1.3] HKVVB carries the application's registration
        // number ("Produktbezeichnung"), which is not public.
        let text = render(SYNC, &Limits::default());
        let hkvvb = text.lines().find(|line| line.contains("HKVVB")).unwrap_or_default();

        assert!(hkvvb.contains("product: ProductId(<redacted>)"), "{hkvvb}");
        assert!(!text.contains("EXAMPLEPRODUCT"), "{text}");
    }

    #[test]
    fn a_product_registration_the_bank_would_refuse_is_not_rendered_either() {
        // Beyond `an ..25` (read tolerantly, still redacted), as binary data
        // and in a group (not decodable: shown by kind and length).
        let long = "SECRETREGISTRATION".repeat(3);
        for product in [long.as_str(), "@18@SECRETREGISTRATION", "SECRET:REGISTRATION"] {
            let segment = format!("HKVVB:4:3+12+0+1+{product}+1.0'");
            let text = render(segment.as_bytes(), &Limits::default());

            assert!(text.starts_with("HKVVB:4:3 "), "{text}");
            assert!(!text.contains("SECRET") && !text.contains("REGISTRATION"), "{text}");
        }
    }

    #[test]
    fn the_signature_tail_is_shown_without_decoding_its_secrets() {
        // [PINTAN B.9.7] HNSHA carries PIN and TAN in "Benutzerdefinierte
        // Signatur" (DE 4). A trace never decodes them: here a PIN beyond
        // `an ..99`, which a decoder would refuse, full of escapes, which the
        // parser copies.
        let pin = format!("{}k", "?+".repeat(120));
        for (tail, tan) in
            [(format!("HNSHA:5:2+4711++{pin}'"), "None"), (format!("HNSHA:5:2+4711++{pin}:99?'1'"), r#""<secret>""#)]
        {
            let text = render(tail.as_bytes(), &Limits::default());

            assert_eq!(text, format!(r#"HNSHA:5:2 <signature tail, pin: "<secret>", tan: {tan}>"#));
        }
    }

    #[test]
    fn bytes_that_are_no_message_render_as_their_size() {
        assert_eq!(render(b"not fints", &Limits::default()), "<9 bytes, not a FinTS message>");
        assert!(render(b"HKXYZ:2:1+a'", &Limits::default()).starts_with("HKXYZ:2:1 <unknown, 12 bytes"));
    }

    #[test]
    fn an_unknown_segment_shows_its_shape_and_codes_but_no_personal_values() {
        // A redacted trace of a real bank shows what the
        // library cannot decode; an account number and a name stay hidden.
        let text = render(b"HIXYZ:5:2:3+1234567890+J+Max Mustermann:7+@3@abc'", &Limits::default());

        assert_eq!(text, "HIXYZ:5:2:3 <unknown, 49 bytes: an10+J+an14:7+bin3>");
    }

    #[test]
    fn the_method_codes_of_3920_are_shown() {
        // [PINTAN B.8.2] 3920 lists the allowed methods as parameters.
        let text = render(b"HIRMS:4:2:3+3920::Zugelassene Verfahren:942:946+0020::Ausgefuehrt'", &Limits::default());

        assert!(text.ends_with(" <parameters 3920: 942, 946>"), "{text}");
    }
}
