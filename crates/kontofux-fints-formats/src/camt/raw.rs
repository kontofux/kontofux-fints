//! An entry that cannot be read, as text for a person to look at.

use crate::model::mask;
use crate::pain::xml::escape;
use crate::xml::Node;

/// `node` as XML without white space between the elements, at least its
/// first `max` bytes. Of the data of a card only the masked number and the
/// sequence number are written ([`crate::Card`]).
pub(super) fn xml(node: &Node, max: usize) -> String {
    let mut out = String::new();
    write(node, max, &mut out);
    out
}

fn write(node: &Node, max: usize, out: &mut String) {
    if out.len() >= max {
        return;
    }
    // `{namespace}local` for an element of another namespace.
    let name = node.name.rsplit('}').next().unwrap_or_default();
    out.push('<');
    out.push_str(name);
    for (key, value) in &node.attributes {
        out.push_str(&format!(" {key}=\"{}\"", escape(value)));
    }
    out.push('>');
    match name {
        "PAN" => out.push_str(&mask(node.text.trim())),
        // The data of the chip, and what else of a card must not be kept.
        "ICCRltdData" => {}
        "PlainCardData" => {
            for child in node.children.iter().filter(|child| matches!(child.name.as_str(), "PAN" | "CardSeqNb")) {
                write(child, max, out);
            }
        }
        _ => {
            out.push_str(&escape(node.text.trim()));
            for child in &node.children {
                write(child, max, out);
            }
        }
    }
    out.push_str(&format!("</{name}>"));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leaf(name: &str, text: &str) -> Node {
        Node { name: name.to_owned(), text: text.to_owned(), ..Node::default() }
    }

    fn node(name: &str, children: Vec<Node>) -> Node {
        Node { name: name.to_owned(), children, ..Node::default() }
    }

    #[test]
    fn an_element_is_written_with_its_attributes_and_escaped() {
        let mut amount = leaf("Amt", " 1,00 ");
        amount.attributes.push(("Ccy".to_owned(), "E\"R".to_owned()));
        let entry = node("Ntry", vec![amount, leaf("{urn:other}AddtlNtryInf", "A & B")]);
        assert_eq!(
            xml(&entry, 1_000),
            "<Ntry><Amt Ccy=\"E&quot;R\">1,00</Amt><AddtlNtryInf>A &amp; B</AddtlNtryInf></Ntry>"
        );
    }

    #[test]
    fn nothing_of_a_card_but_its_masked_number_is_written() {
        let security = node("CardSctyCd", vec![leaf("CSCVal", "123")]);
        let data = vec![leaf("PAN", "4111111111111111"), leaf("XpryDt", "2030-01"), security];
        let card = node("CardTx", vec![node("PlainCardData", data), leaf("ICCRltdData", "SECRET")]);
        assert_eq!(
            xml(&card, 1_000),
            "<CardTx><PlainCardData><PAN>************1111</PAN></PlainCardData><ICCRltdData></ICCRltdData></CardTx>"
        );
    }

    #[test]
    fn writing_stops_once_the_bound_is_reached() {
        let entry = node("Ntry", (0..1_000).map(|_| leaf("Ustrd", "Miete")).collect());
        assert!(xml(&entry, 100).len() < 200);
    }
}
