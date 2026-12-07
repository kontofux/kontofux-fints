//! Tests of the bounded XML reader.

use super::*;

fn read(document: &str, limits: &Limits) -> Result<(Root, Node), ReadError> {
    let mut reader = Reader::new(document.as_bytes(), limits);
    let root = reader.root()?;
    let mut node = Node { name: root.name.clone(), ..Node::default() };
    while let Some(start) = reader.next_child()? {
        node.children.push(reader.node(start)?);
    }
    reader.finish()?;
    Ok((root, node))
}

const DOCUMENT: &str = r#"<?xml version="1.0"?>
    <ns:Document xmlns:ns="urn:iso:std:iso:20022:tech:xsd:camt.053.001.08">
      <ns:Amt Ccy="EUR">1.00</ns:Amt>
      <ns:Nm>M&#252;ller &amp; S&#xF6;hne <![CDATA[<GmbH>]]></ns:Nm>
      <ns:Empty/>
    </ns:Document>"#;

#[test]
fn elements_text_attributes_and_references_are_read() {
    let (root, node) = read(DOCUMENT, &Limits::default()).unwrap();
    assert_eq!(root.name, "Document");
    assert_eq!(root.schema.map(|schema| schema.to_string()).as_deref(), Some("camt.053.001.08"));
    assert_eq!(node.value_at(&["Amt"]), Some("1.00"));
    assert_eq!(node.child("Amt").and_then(|amount| amount.attribute("Ccy")), Some("EUR"));
    assert_eq!(node.value_at(&["Nm"]), Some("Müller & Söhne <GmbH>"));
    assert!(node.child("Empty").is_some_and(|empty| empty.value().is_none()));
}

#[test]
fn a_namespace_outside_iso_20022_names_no_schema() {
    let document = r#"<Document xmlns="urn:example:camt.053.001.08"/>"#;
    assert_eq!(read(document, &Limits::default()).unwrap().0.schema, None);
}

#[test]
fn documents_that_are_not_xml_are_not_recognised() {
    for other in [":20:STARTUMSE\r\n", "", "   ", "%PDF"] {
        assert_eq!(read(other, &Limits::default()), Err(ReadError::NotRecognised), "{other:?}");
    }
}

#[test]
fn entities_beyond_the_predefined_ones_are_refused() {
    for document in [
        "<!DOCTYPE d [<!ENTITY e 'x'>]><d>&e;</d>",
        "<d>&e;</d>",
        "<d>&#0;</d>",
        "<d a='&e;'/>",
        "<d></e>",
        "<d><e></d>",
        "<d>",
        "<d/><e/>",
        "<d/><?xml version='1.0'?>",
    ] {
        assert!(matches!(read(document, &Limits::default()), Err(ReadError::Malformed(_))), "{document}");
    }
}

#[test]
fn depth_and_text_are_bounded() {
    let limits = Limits { max_depth: 2, ..Limits::default() };
    assert!(read("<a><b/></a>", &limits).is_ok());
    assert_eq!(read("<a><b><c/></b></a>", &limits), Err(ReadError::TooLarge(LimitKind::Depth)));
    let limits = Limits { max_text_len: 3, ..Limits::default() };
    assert!(read("<a><b>abc</b>\n            </a>", &limits).is_ok());
    assert_eq!(read("<a><b>abcd</b></a>", &limits), Err(ReadError::TooLarge(LimitKind::TextLen)));
    assert_eq!(read("<a><b c='abcd'/></a>", &limits), Err(ReadError::TooLarge(LimitKind::TextLen)));
}

#[test]
fn a_malformed_document_names_where() {
    let Err(ReadError::Malformed(location)) = read("<a>\n<b>\n</c></a>", &Limits::default()) else {
        panic!("not malformed")
    };
    assert_eq!(location.line, Some(3));
    assert!(location.field.starts_with("a/b"), "{location:?}");
}

#[test]
fn elements_know_their_line() {
    let (_, node) = read("<a>\n<b>\n<c>x</c></b>\n<d/></a>", &Limits::default()).unwrap();
    assert_eq!(node.children.iter().map(|child| child.line).collect::<Vec<_>>(), [2, 4]);
    assert_eq!(node.child("b").and_then(|b| b.child("c")).map(|c| c.line), Some(3));
}

#[test]
fn characters_xml_does_not_allow_are_refused_also_as_references() {
    for document in
        ["<d>&#1;</d>", "<d>&#x1B;[31m</d>", "<d>&#xFFFE;</d>", "<d>\u{1}</d>", "<d a='\u{7}'/>", "<d a='&#x8;'/>"]
    {
        assert!(matches!(read(document, &Limits::default()), Err(ReadError::Malformed(_))), "{document:?}");
    }
    assert!(read("<d>&#9;&#xA;&#x20AC;</d>", &Limits::default()).is_ok());
}

#[test]
fn elements_of_another_namespace_do_not_pass_for_the_schemas() {
    let document = r#"<Document xmlns="urn:iso:std:iso:20022:tech:xsd:camt.053.001.08" xmlns:x="urn:x">
        <Amt>1.00</Amt><x:Amt>9.99</x:Amt><Nm xmlns="">N</Nm></Document>"#;
    let (_, node) = read(document, &Limits::default()).unwrap();
    let names: Vec<&str> = node.children.iter().map(|child| child.name.as_str()).collect();
    assert_eq!(names, ["Amt", "{urn:x}Amt", "{}Nm"]);
    assert_eq!(node.value_at(&["Amt"]), Some("1.00"));
}

#[test]
fn an_undeclared_prefix_is_malformed() {
    let document = r#"<Document xmlns="urn:iso:std:iso:20022:tech:xsd:camt.053.001.08"><y:Amt/></Document>"#;
    assert!(matches!(read(document, &Limits::default()), Err(ReadError::Malformed(_))));
}

#[test]
fn a_tree_is_bounded_by_its_number_of_elements() {
    let limits = Limits { max_nodes: 3, ..Limits::default() };
    assert!(read("<r><a><b/><c/></a></r>", &limits).is_ok());
    assert_eq!(read("<r><a><b/><c/><d/></a></r>", &limits), Err(ReadError::TooLarge(LimitKind::Nodes)));
}

#[test]
fn skipping_builds_nothing_and_is_not_bounded_by_the_tree_limit() {
    let limits = Limits { max_nodes: 2, ..Limits::default() };
    let document = format!("<r><skip>{}</skip><keep><x>1</x></keep></r>", "<a/>".repeat(10_000));
    let mut reader = Reader::new(document.as_bytes(), &limits);
    reader.root().unwrap();
    let skipped = reader.next_child().unwrap().unwrap();
    reader.skip(skipped).unwrap();
    let kept = reader.next_child().unwrap().unwrap();
    assert_eq!(reader.node(kept).unwrap().value_at(&["x"]), Some("1"));
    assert_eq!(reader.next_child(), Ok(None));
    reader.finish().unwrap();
}

#[test]
fn skipping_still_refuses_what_is_not_well_formed() {
    for content in ["<a></b>", "&e;", "\u{1}", "<a>"] {
        let document = format!("<r><skip>{content}</skip></r>");
        let mut reader = Reader::new(document.as_bytes(), &Limits::default());
        reader.root().unwrap();
        let skipped = reader.next_child().unwrap().unwrap();
        assert!(matches!(reader.skip(skipped), Err(ReadError::Malformed(_))), "{content:?}");
    }
}

#[test]
fn the_prologue_is_bounded() {
    let mut document = "<!--x-->".repeat(MAX_PROLOGUE_EVENTS);
    document.push_str("<Document/>");
    assert_eq!(Reader::new(document.as_bytes(), &Limits::default()).root(), Err(ReadError::NotRecognised));
}
