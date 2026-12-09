//! Records of a semicolon-separated spreadsheet export.
//!
//! The dialect of the institute list: fields separated by `;`, records by
//! CR LF (LF alone is accepted), a field in double quotes may contain
//! separators, line breaks and doubled quotes (`""`). A quote inside an
//! unquoted field is an ordinary character, as spreadsheet programs write
//! it.

/// One record: its fields and the line of the file it starts on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    /// The line the record starts on, counted from one.
    pub line: usize,
    /// The fields, unquoted.
    pub fields: Vec<String>,
}

/// Why the text is not a well-formed export.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CsvError {
    /// A quoted field that starts on this line is never closed.
    UnterminatedQuote(usize),
    /// Text follows the closing quote of a field on this line.
    TextAfterQuote(usize),
}

/// Splits `text` into records. A line break at the end of the text ends
/// the last record; it does not start an empty one.
///
/// # Errors
///
/// [`CsvError`] naming the line of a quoted field that is not closed or is
/// followed by text before the next separator.
pub fn records(text: &str) -> Result<Vec<Record>, CsvError> {
    let mut records = Vec::new();
    let mut chars = text.chars().peekable();
    let mut line = 1usize;
    while chars.peek().is_some() {
        let start = line;
        let mut fields = Vec::new();
        let mut field = String::new();
        loop {
            if field.is_empty() && chars.peek() == Some(&'"') {
                chars.next();
                quoted(&mut chars, &mut field, &mut line, start)?;
                if !matches!(chars.peek(), None | Some(';' | '\r' | '\n')) {
                    return Err(CsvError::TextAfterQuote(line));
                }
            }
            match chars.next() {
                None => break,
                Some(';') => fields.push(std::mem::take(&mut field)),
                Some('\n') => break,
                Some('\r') if chars.peek() == Some(&'\n') => {
                    chars.next();
                    break;
                }
                Some(character) => field.push(character),
            }
        }
        fields.push(field);
        records.push(Record { line: start, fields });
        line = line.saturating_add(1);
    }
    Ok(records)
}

/// Reads a quoted field after its opening quote, up to and including the
/// closing one.
fn quoted(
    chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
    field: &mut String,
    line: &mut usize,
    start: usize,
) -> Result<(), CsvError> {
    loop {
        match chars.next() {
            None => return Err(CsvError::UnterminatedQuote(start)),
            Some('"') if chars.peek() == Some(&'"') => {
                chars.next();
                field.push('"');
            }
            Some('"') => return Ok(()),
            Some(character) => {
                if character == '\n' {
                    *line = line.saturating_add(1);
                }
                field.push(character);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(text: &str) -> Vec<Vec<String>> {
        records(text).unwrap().into_iter().map(|record| record.fields).collect()
    }

    #[test]
    fn records_are_split_at_line_breaks_and_fields_at_semicolons() {
        assert_eq!(fields("a;b;\r\n;c;d\n"), [vec!["a", "b", ""], vec!["", "c", "d"]]);
        assert_eq!(fields("a;b"), [vec!["a", "b"]]);
        assert_eq!(fields("\r\n"), [vec![""]]);
        assert!(records("").unwrap().is_empty());
    }

    #[test]
    fn quoted_fields_keep_separators_line_breaks_and_doubled_quotes() {
        let records = records("1;\"Bank \r\n(vormals \"\"Alt\"\"; Ort)\";x\r\n2;y;z\r\n").unwrap();
        assert_eq!(records[0].fields, ["1", "Bank \r\n(vormals \"Alt\"; Ort)", "x"]);
        assert_eq!((records[0].line, records[1].line), (1, 3));
        assert_eq!(fields("\"\";\"a\""), [vec!["", "a"]]);
    }

    #[test]
    fn a_quote_inside_an_unquoted_field_is_a_character() {
        assert_eq!(fields("Bank \"Nord\";x"), [vec!["Bank \"Nord\"", "x"]]);
    }

    #[test]
    fn broken_quoting_is_refused_with_its_line() {
        assert_eq!(records("a\r\nb;\"open\r\nstill open"), Err(CsvError::UnterminatedQuote(2)));
        assert_eq!(records("a\r\n\"closed\"text;b"), Err(CsvError::TextAfterQuote(2)));
    }
}
