//! An entry that cannot be read, as text for a person to look at.

use crate::model::mask;
use crate::pain::xml::escape;
use crate::xml::Node;

/// The elements written without their content, wherever they are: what
/// authorises payments with a card (`PlainCardData`, the chip), the account
/// of a prepaid card, and data in a form of the bank's own, which may be
/// anything (German banks map their card data from such blocks).
const WITHHELD: [&str; 11] = [
    "XpryDt",
    "FctvDt",
    "SvcCd",
    "TrckData",
    "TrckVal",
    "CardSctyCd",
    "CSCVal",
    "ICCRltdData",
    "AddtlCardData",
    "PrePdAcct",
    "SplmtryData",
];

/// `node` as XML without white space between the elements, at least its
/// first `max` bytes. Of the elements for the data of a card only the masked
/// number and the sequence number are written ([`crate::Card`]); texts are
/// written as the bank sent them, whatever they hold.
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
        name if WITHHELD.contains(&name) => {}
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
    fn the_data_of_a_card_is_withheld_wherever_it_is() {
        let card = node("CardData", vec![leaf("PAN", "4111111111111111"), leaf("XpryDt", "2030-01")]);
        let other = node("Crd", vec![card.clone(), leaf("{urn:other}SvcCd", "201"), leaf("AddtlCardData", "PIN 1")]);
        assert_eq!(
            xml(&other, 1_000),
            "<Crd><CardData><PAN>************1111</PAN><XpryDt></XpryDt></CardData><SvcCd></SvcCd>\
             <AddtlCardData></AddtlCardData></Crd>"
        );
        let prepaid = node("PrePdAcct", vec![node("Id", vec![node("Othr", vec![leaf("Id", "0815")])])]);
        let supplement = node("SplmtryData", vec![node("Envlp", vec![card])]);
        assert_eq!(
            xml(&node("CardTx", vec![prepaid, supplement]), 1_000),
            "<CardTx><PrePdAcct></PrePdAcct><SplmtryData></SplmtryData></CardTx>"
        );
    }

    #[test]
    fn writing_stops_once_the_bound_is_reached() {
        let entry = node("Ntry", (0..1_000).map(|_| leaf("Ustrd", "Miete")).collect());
        assert!(xml(&entry, 100).len() < 200);
    }
}
