//! A reader for untrusted XML documents, bounded by [`Limits`].
//!
//! - No document type: a `<!DOCTYPE …>` is refused, so no entity is ever
//!   defined, expanded or resolved from outside; references other than the
//!   five predefined entities and character references are refused.
//! - Well-formed or refused: mismatched or missing end tags, undeclared
//!   namespace prefixes, text that is not UTF-8, characters XML 1.0 does
//!   not allow (`Char`, also as character references such as `&#x1B;`)
//!   and a document that ends early are [`ReadError::Malformed`].
//! - Namespaces are resolved: an element in another namespace than the
//!   root's is named `{namespace}local`, so that it never passes for an
//!   element of the schema and is reported as unknown where it matters.
//! - Bounded: the nesting depth by [`Limits::max_depth`], every text and
//!   attribute value by [`Limits::max_text_len`], a tree read as a whole by
//!   [`Limits::max_nodes`]; the document as a whole is bounded by the
//!   caller.
//!
//! Elements are read either one event at a time (`next_child`, for the
//! long sequences of a document such as its entries), skipped without
//! being built (`skip`), or as a whole [`Node`] (`node`, for one entry);
//! building a node is iterative, so deep nesting cannot exhaust the stack.

use std::borrow::Cow;

use quick_xml::events::{BytesRef, BytesStart, Event};
use quick_xml::name::ResolveResult;
use quick_xml::{NsReader, XmlVersion};

use super::Node;
use super::text::{Lines, is_xml_text};
use crate::diag::{LimitKind, Limits, Location, ReadError};
use crate::iso20022::{ISO_20022_NAMESPACE, Schema};

/// How many XML events may precede the root element (declaration, comments,
/// processing instructions, white space).
pub(crate) const MAX_PROLOGUE_EVENTS: usize = 64;

/// The root element of a document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Root {
    /// Its local name.
    pub name: String,
    /// The ISO 20022 schema its namespace names, if it names one.
    pub schema: Option<Schema>,
}

/// The start of an element.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Start {
    /// The local name, or `{namespace}local` outside the root's namespace.
    pub name: String,
    pub attributes: Vec<(String, String)>,
    /// The line the start tag ends on, counted from one.
    pub line: u32,
}

/// The namespace an element is in, relative to the root's.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Namespace {
    /// The root's namespace (or none, where the root has none either).
    Root,
    /// Another namespace, or none in a document whose root has one.
    Other(String),
    /// A prefix that no declaration binds: not namespace-well-formed.
    Undeclared,
}

/// One step through the document, its content checked.
#[derive(Debug)]
enum Content<'a> {
    Start(Start),
    End,
    Text(Cow<'a, str>),
    Eof,
    /// A comment or a processing instruction.
    Other,
}

/// Reads one document.
#[derive(Debug)]
pub(crate) struct Reader<'a> {
    inner: NsReader<&'a [u8]>,
    document: &'a [u8],
    max_depth: usize,
    max_text_len: usize,
    max_nodes: usize,
    /// The local names of the open elements, outermost first.
    open: Vec<String>,
    /// The namespace of the root element, once it is read.
    namespace: Option<String>,
    lines: Lines,
}

impl<'a> Reader<'a> {
    pub(crate) fn new(document: &'a [u8], limits: &Limits) -> Self {
        let document = document.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(document);
        let mut inner = NsReader::from_reader(document);
        inner.config_mut().expand_empty_elements = true;
        Self {
            inner,
            document,
            max_depth: limits.max_depth,
            max_text_len: limits.max_text_len,
            max_nodes: limits.max_nodes,
            open: Vec::new(),
            namespace: None,
            lines: Lines::default(),
        }
    }

    /// Reads up to the start of the root element. A document that does not
    /// start like XML, or not within [`MAX_PROLOGUE_EVENTS`], is
    /// [`ReadError::NotRecognised`].
    pub(crate) fn root(&mut self) -> Result<Root, ReadError> {
        for _ in 0..MAX_PROLOGUE_EVENTS {
            let Ok((namespace, event)) = self.read() else { return Err(ReadError::NotRecognised) };
            match event {
                Event::Start(element) => {
                    let namespace = match namespace {
                        Namespace::Root => None,
                        Namespace::Other(namespace) => Some(namespace),
                        Namespace::Undeclared => return Err(ReadError::NotRecognised),
                    };
                    let start = self.start(&element, Namespace::Root)?;
                    self.open.push(start.name.clone());
                    let schema = namespace
                        .as_deref()
                        .and_then(|namespace| namespace.strip_prefix(ISO_20022_NAMESPACE))
                        .and_then(Schema::parse);
                    self.namespace = namespace;
                    return Ok(Root { name: start.name, schema });
                }
                Event::Decl(_) | Event::Comment(_) | Event::PI(_) => {}
                Event::Text(text) if text.iter().all(u8::is_ascii_whitespace) => {}
                Event::DocType(_) => return Err(self.malformed()),
                _ => return Err(ReadError::NotRecognised),
            }
        }
        Err(ReadError::NotRecognised)
    }

    /// The next child of the current element, or `None` at its end. Text
    /// between child elements is not content: it is checked and skipped.
    pub(crate) fn next_child(&mut self) -> Result<Option<Start>, ReadError> {
        loop {
            match self.next()? {
                Content::Start(start) => return Ok(Some(start)),
                Content::End => return Ok(None),
                Content::Eof => return Err(self.malformed()),
                Content::Text(_) | Content::Other => {}
            }
        }
    }

    /// Reads the content of the element that `start` started, up to its
    /// end, as one tree of at most [`Limits::max_nodes`] elements.
    pub(crate) fn node(&mut self, start: Start) -> Result<Node, ReadError> {
        let mut nodes = 1usize;
        let mut stack = vec![Node::from(start)];
        loop {
            match self.next()? {
                Content::Start(start) => {
                    nodes = nodes.saturating_add(1);
                    if nodes > self.max_nodes {
                        return Err(ReadError::TooLarge(LimitKind::Nodes));
                    }
                    stack.push(Node::from(start));
                }
                Content::End => {
                    let done = stack.pop().ok_or_else(|| self.malformed())?;
                    match stack.last_mut() {
                        Some(parent) => {
                            parent.text.clear();
                            parent.children.push(done);
                        }
                        None => return Ok(done),
                    }
                }
                Content::Text(text) => self.append(stack.last_mut(), &text)?,
                Content::Eof => return Err(self.malformed()),
                Content::Other => {}
            }
        }
    }

    /// Skips the content of the element just started, checking it as it
    /// goes but without building anything of it.
    pub(crate) fn skip(&mut self, _start: Start) -> Result<(), ReadError> {
        let mut depth = 0usize;
        loop {
            match self.next()? {
                Content::Start(_) => depth = depth.saturating_add(1),
                Content::End => match depth.checked_sub(1) {
                    Some(outer) => depth = outer,
                    None => return Ok(()),
                },
                Content::Eof => return Err(self.malformed()),
                Content::Text(_) | Content::Other => {}
            }
        }
    }

    /// Reads the rest after the root element: nothing but comments,
    /// processing instructions and white space.
    pub(crate) fn finish(&mut self) -> Result<(), ReadError> {
        loop {
            match self.next()? {
                Content::Eof => return Ok(()),
                Content::Other => {}
                Content::Text(text) if text.trim().is_empty() => {}
                _ => return Err(self.malformed()),
            }
        }
    }

    /// The next event and the namespace of its element, relative to the
    /// root's.
    fn read(&mut self) -> quick_xml::Result<(Namespace, Event<'a>)> {
        let root = self.namespace.as_deref();
        let (resolved, event) = self.inner.read_resolved_event()?;
        let namespace = match resolved {
            ResolveResult::Bound(bound) if root.is_some_and(|root| root.as_bytes() == bound.as_ref()) => {
                Namespace::Root
            }
            ResolveResult::Bound(bound) => Namespace::Other(String::from_utf8_lossy(bound.as_ref()).into_owned()),
            ResolveResult::Unbound if root.is_none() => Namespace::Root,
            ResolveResult::Unbound => Namespace::Other(String::new()),
            ResolveResult::Unknown(_) => Namespace::Undeclared,
        };
        Ok((namespace, event))
    }

    /// The next step, with the open elements tracked and bounded and every
    /// text checked.
    fn next(&mut self) -> Result<Content<'a>, ReadError> {
        let (namespace, event) = self.read().map_err(|_| self.malformed())?;
        match event {
            Event::Start(element) => {
                if self.open.len() >= self.max_depth {
                    return Err(ReadError::TooLarge(LimitKind::Depth));
                }
                let start = self.start(&element, namespace)?;
                self.open.push(start.name.clone());
                Ok(Content::Start(start))
            }
            Event::End(_) => {
                self.open.pop();
                Ok(Content::End)
            }
            Event::Text(text) => self.checked(text.xml10_content().ok()),
            Event::CData(data) => self.checked(data.decode().ok()),
            Event::GeneralRef(reference) => self.reference(&reference).map(|text| Content::Text(Cow::Owned(text))),
            Event::Comment(_) | Event::PI(_) => Ok(Content::Other),
            Event::Eof => Ok(Content::Eof),
            Event::DocType(_) | Event::Decl(_) | Event::Empty(_) => Err(self.malformed()),
        }
    }

    /// Text that decoded and has only characters XML allows.
    fn checked(&self, text: Option<Cow<'a, str>>) -> Result<Content<'a>, ReadError> {
        match text {
            Some(text) if is_xml_text(&text) => Ok(Content::Text(text)),
            _ => Err(self.malformed()),
        }
    }

    /// The name and attributes of a start tag.
    fn start(&mut self, element: &BytesStart<'_>, namespace: Namespace) -> Result<Start, ReadError> {
        let local = std::str::from_utf8(element.local_name().as_ref()).map_err(|_| self.malformed())?.to_owned();
        let name = match namespace {
            Namespace::Root => local,
            Namespace::Other(namespace) => format!("{{{namespace}}}{local}"),
            Namespace::Undeclared => return Err(self.malformed()),
        };
        let mut attributes = Vec::new();
        for attribute in element.attributes() {
            let attribute = attribute.map_err(|_| self.malformed())?;
            let key = String::from_utf8(attribute.key.as_ref().to_vec()).map_err(|_| self.malformed())?;
            let value = attribute
                .decoded_and_normalized_value(XmlVersion::Implicit1_0, self.inner.decoder())
                .map_err(|_| self.malformed())?;
            if value.len() > self.max_text_len {
                return Err(ReadError::TooLarge(LimitKind::TextLen));
            }
            if !is_xml_text(&value) {
                return Err(self.malformed());
            }
            attributes.push((key, value.into_owned()));
        }
        let position = usize::try_from(self.inner.buffer_position()).unwrap_or(usize::MAX);
        let line = self.lines.at(self.document, position);
        Ok(Start { name, attributes, line })
    }

    /// Appends text to the element being read. Text of an element with
    /// child elements is not content (ISO 20022 has no mixed content), and
    /// white space before any other text is not kept.
    fn append(&self, node: Option<&mut Node>, text: &str) -> Result<(), ReadError> {
        let Some(node) = node else { return Ok(()) };
        if !node.children.is_empty() || (node.text.is_empty() && text.trim().is_empty()) {
            return Ok(());
        }
        node.text.push_str(text);
        if node.text.len() > self.max_text_len {
            return Err(ReadError::TooLarge(LimitKind::TextLen));
        }
        Ok(())
    }

    /// The text of a reference: a character reference to a character XML
    /// allows, or one of the five predefined entities. Anything else would
    /// need a definition, which a document without a document type cannot
    /// have.
    fn reference(&self, reference: &BytesRef<'_>) -> Result<String, ReadError> {
        if reference.is_char_ref() {
            let character = reference.resolve_char_ref().ok().flatten().ok_or_else(|| self.malformed())?;
            let text = character.to_string();
            return if is_xml_text(&text) { Ok(text) } else { Err(self.malformed()) };
        }
        let name = reference.decode().map_err(|_| self.malformed())?;
        quick_xml::escape::resolve_predefined_entity(&name).map(str::to_owned).ok_or_else(|| self.malformed())
    }

    /// The error for a document that is not well-formed, at the current
    /// position: the line and the path of open elements.
    fn malformed(&self) -> ReadError {
        let position = usize::try_from(self.inner.buffer_position()).unwrap_or(usize::MAX);
        let line = Lines::default().at(self.document, position);
        ReadError::Malformed(Location::new(Some(line), self.open.join("/")))
    }
}

impl From<Start> for Node {
    fn from(start: Start) -> Self {
        Node { name: start.name, attributes: start.attributes, line: start.line, ..Node::default() }
    }
}

#[cfg(test)]
#[path = "reader_tests.rs"]
mod tests;
