//! The canonical XML form of the written documents: UTF-8, the
//! declaration, one element per line indented by two blanks per level, a
//! line feed after every line, attributes only where the schema has them,
//! and only the characters that XML requires escaped.

use super::WriteOptions;
use crate::diag::WriteError;
use crate::iso20022::Schema;

/// Writes one document in the canonical form.
#[derive(Debug)]
pub(crate) struct Writer {
    out: String,
    open: Vec<&'static str>,
}

impl Writer {
    /// A document with the root element `Document` in `namespace`.
    #[cfg(test)]
    pub(crate) fn new(namespace: &str) -> Self {
        Self::with_location(namespace, None)
    }

    /// A document of `schema`, with the schema location where `options`
    /// ask for it: `xsi:schemaLocation="<namespace> <schema>.xsd"`, as every
    /// example of the DFÜ agreement has it ([DK 26.11 2.2.1]).
    pub(crate) fn for_schema(schema: Schema, options: WriteOptions) -> Self {
        let location = options.schema_location.then(|| format!("{} {schema}.xsd", schema.namespace()));
        Self::with_location(&schema.namespace(), location.as_deref())
    }

    fn with_location(namespace: &str, location: Option<&str>) -> Self {
        let mut out = String::with_capacity(4096);
        out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Document xmlns=\"");
        out.push_str(&escape(namespace));
        if let Some(location) = location {
            out.push_str("\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:schemaLocation=\"");
            out.push_str(&escape(location));
        }
        out.push_str("\">\n");
        Self { out, open: vec!["Document"] }
    }

    /// Writes the element `name` with the content `body` writes.
    pub(crate) fn element<F>(&mut self, name: &'static str, body: F) -> Result<(), WriteError>
    where
        F: FnOnce(&mut Self) -> Result<(), WriteError>,
    {
        self.indent();
        self.out.push('<');
        self.out.push_str(name);
        self.out.push_str(">\n");
        self.open.push(name);
        body(self)?;
        self.open.pop();
        self.indent();
        self.out.push_str("</");
        self.out.push_str(name);
        self.out.push_str(">\n");
        Ok(())
    }

    /// Writes the element `name` with the text `text`.
    pub(crate) fn leaf(&mut self, name: &'static str, text: &str) {
        self.leaf_with(name, None, text);
    }

    /// Writes an amount in euro: `<InstdAmt Ccy="EUR">12.50</InstdAmt>`.
    pub(crate) fn euro(&mut self, name: &'static str, cents: i64) {
        self.leaf_with(name, Some(("Ccy", "EUR")), &format_cents(cents));
    }

    /// The finished document.
    pub(crate) fn finish(mut self) -> Vec<u8> {
        self.out.push_str("</Document>\n");
        self.out.into_bytes()
    }

    fn leaf_with(&mut self, name: &'static str, attribute: Option<(&str, &str)>, text: &str) {
        self.indent();
        self.out.push('<');
        self.out.push_str(name);
        if let Some((key, value)) = attribute {
            self.out.push(' ');
            self.out.push_str(key);
            self.out.push_str("=\"");
            self.out.push_str(&escape(value));
            self.out.push('"');
        }
        self.out.push('>');
        self.out.push_str(&escape(text));
        self.out.push_str("</");
        self.out.push_str(name);
        self.out.push_str(">\n");
    }

    fn indent(&mut self) {
        for _ in 0..self.open.len() {
            self.out.push_str("  ");
        }
    }
}

/// Cents as an amount with a point and two decimal places: `12.50`.
pub(crate) fn format_cents(cents: i64) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    let cents = cents.unsigned_abs();
    format!("{sign}{}.{:02}", cents / 100, cents % 100)
}

/// Escapes what XML requires in text and attribute values. The character
/// sets of the writers leave only `&` to escape; `'` is written as it is.
pub(crate) fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            other => out.push(other),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elements_are_indented_one_per_line() {
        let mut writer = Writer::new("urn:x");
        writer
            .element("A", |writer| {
                writer.leaf("B", "Müller & O'Neill <1>");
                writer.euro("C", 1_250);
                Ok(())
            })
            .unwrap();
        let text = String::from_utf8(writer.finish()).unwrap();
        assert_eq!(
            text,
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Document xmlns=\"urn:x\">\n  <A>\n    \
             <B>Müller &amp; O'Neill &lt;1&gt;</B>\n    <C Ccy=\"EUR\">12.50</C>\n  </A>\n</Document>\n"
        );
    }

    #[test]
    fn cents_have_two_places() {
        assert_eq!(
            (format_cents(1), format_cents(1_250), format_cents(99_999_999_999)),
            ("0.01".to_owned(), "12.50".to_owned(), "999999999.99".to_owned())
        );
        assert_eq!(format_cents(-5), "-0.05");
    }
}
