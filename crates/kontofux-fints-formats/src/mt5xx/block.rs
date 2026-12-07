//! The blocks of an MT 5xx message: the fields between `:16R:` and the
//! `:16S:` of the same name, nested ([Datenformate C.1 to C.5]: "Blockanfang",
//! "Blockende" of every sequence and subsequence).

use crate::diag::{LimitKind, ReadError};
use crate::swift::lexer::Field;

use super::malformed;

/// One block: a sequence such as `GENL` or `FIN`, with its fields and the
/// blocks within it, each in document order. The message itself is the
/// block without a name.
#[derive(Debug, Clone, Default)]
pub(crate) struct Block<'a> {
    /// The name after `:16R:`; empty for the message.
    pub name: &'a str,
    /// The line of its `:16R:`.
    pub line: u32,
    /// Its own fields, without those of the blocks within it.
    pub fields: Vec<Field<'a>>,
    /// The blocks within it.
    pub blocks: Vec<Block<'a>>,
}

impl<'a> Block<'a> {
    /// The first block within this one named `name`.
    pub fn first(&self, name: &str) -> Option<&Block<'a>> {
        self.blocks.iter().find(|block| block.name == name)
    }

    /// Where the block starts, for a diagnostic: `:16R:FIN`.
    pub fn location(&self) -> String {
        format!(":16R:{}", self.name)
    }
}

/// Builds the blocks of a message from its fields, without recursion: a
/// block nested deeper than `max_depth` is [`ReadError::TooLarge`]; a
/// `:16S:` that does not close the block open at that point, and a block
/// still open at the end of the message, are [`ReadError::Malformed`]
/// ("a block that is not closed before the message ends").
pub(crate) fn blocks(fields: Vec<Field<'_>>, max_depth: usize) -> Result<Block<'_>, ReadError> {
    let mut open: Vec<Block<'_>> = vec![Block::default()];
    for field in fields {
        match field.tag {
            ":16R:" => {
                if open.len() > max_depth {
                    return Err(ReadError::TooLarge(LimitKind::Depth));
                }
                open.push(Block { name: field.first().trim(), line: field.line, ..Block::default() });
            }
            ":16S:" => {
                let name = field.first().trim();
                let closed = match open.pop() {
                    Some(block) if !block.name.is_empty() && block.name == name => block,
                    _ => return Err(malformed(format!(":16S:{name}"), field.line)),
                };
                if let Some(parent) = open.last_mut() {
                    parent.blocks.push(closed);
                }
            }
            _ => {
                if let Some(current) = open.last_mut() {
                    current.fields.push(field);
                }
            }
        }
    }
    let message = open.pop().unwrap_or_default();
    if !message.name.is_empty() {
        return Err(malformed(message.location(), message.line));
    }
    Ok(message)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(tag: &'static str, text: &'static str, line: u32) -> Field<'static> {
        Field { tag, line, lines: vec![text], len: text.len() }
    }

    fn fields(spec: &[(&'static str, &'static str)]) -> Vec<Field<'static>> {
        spec.iter().zip(1..).map(|(&(tag, text), line)| field(tag, text, line)).collect()
    }

    #[test]
    fn blocks_nest_and_keep_their_fields_in_order() {
        let message = blocks(
            fields(&[
                (":16R:", "GENL"),
                (":28E:", "1/ONLY"),
                (":16S:", "GENL"),
                (":16R:", "FIN"),
                (":35B:", "/DE/123456"),
                (":16R:", "SUBBAL"),
                (":93C:", ":TAVI//UNIT/AVAI/1,"),
                (":16S:", "SUBBAL"),
                (":19A:", ":HOLD//EUR1,"),
                (":16S:", "FIN"),
            ]),
            64,
        )
        .unwrap();
        let names: Vec<_> = message.blocks.iter().map(|block| block.name).collect();
        assert_eq!(names, ["GENL", "FIN"]);
        let fin = message.first("FIN").unwrap();
        let tags: Vec<_> = fin.fields.iter().map(|field| field.tag).collect();
        assert_eq!(tags, [":35B:", ":19A:"]);
        assert_eq!((fin.line, fin.blocks.len()), (4, 1));
        assert_eq!(fin.location(), ":16R:FIN");
    }

    #[test]
    fn a_block_closed_by_another_name_or_never_is_malformed() {
        let wrong = blocks(fields(&[(":16R:", "GENX"), (":16S:", "GENL")]), 64);
        assert!(matches!(wrong, Err(ReadError::Malformed(location)) if location.field == ":16S:GENL"));
        let open = blocks(fields(&[(":16R:", "FIN"), (":16R:", "ADDINFO"), (":16S:", "ADDINFO")]), 64);
        assert!(matches!(open, Err(ReadError::Malformed(location)) if location.field == ":16R:FIN"));
        let stray = blocks(fields(&[(":16S:", "FIN")]), 64);
        assert!(matches!(stray, Err(ReadError::Malformed(location)) if location.field == ":16S:FIN"));
    }

    #[test]
    fn nesting_is_bounded() {
        let deep =
            fields(&[(":16R:", "A"), (":16R:", "B"), (":16R:", "C"), (":16S:", "C"), (":16S:", "B"), (":16S:", "A")]);
        assert!(blocks(deep.clone(), 3).is_ok());
        assert_eq!(blocks(deep[..2].to_vec(), 1).unwrap_err(), ReadError::TooLarge(LimitKind::Depth));
    }
}
