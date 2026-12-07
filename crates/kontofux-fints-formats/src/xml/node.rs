//! An element of an XML document with its content, as the readers look at
//! it: name, attributes, text and child elements.

/// One element and everything in it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Node {
    /// The local name, without a namespace prefix; `{namespace}local` for
    /// an element outside the namespace of the document's root.
    pub name: String,
    /// The attributes, by their name as written (with a prefix where they
    /// have one), with their values unescaped.
    pub attributes: Vec<(String, String)>,
    /// The line the start tag ends on, counted from one.
    pub line: u32,
    /// The text of an element without child elements.
    pub text: String,
    /// The child elements, in document order.
    pub children: Vec<Node>,
}

impl Node {
    /// The text, without surrounding white space; `None` if empty.
    pub fn value(&self) -> Option<&str> {
        let text = self.text.trim();
        (!text.is_empty()).then_some(text)
    }

    /// The first child called `name`.
    pub fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|child| child.name == name)
    }

    /// Every child called `name`, in document order.
    pub fn children<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Node> + 'a {
        self.children.iter().filter(move |child| child.name == name)
    }

    /// The first element at `path` below this one: `["Tp", "CdOrPrtry",
    /// "Cd"]`.
    pub fn at(&self, path: &[&str]) -> Option<&Node> {
        path.iter().try_fold(self, |node, name| node.child(name))
    }

    /// The text of the first element at `path`.
    pub fn value_at(&self, path: &[&str]) -> Option<&str> {
        self.at(path)?.value()
    }

    /// The text at the first of `paths` that has one: the spellings of one
    /// element in different versions of a schema.
    pub fn value_at_any(&self, paths: &[&[&str]]) -> Option<&str> {
        paths.iter().find_map(|path| self.value_at(path))
    }

    /// The value of the attribute `name`.
    pub fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str())
    }

    /// The names of the children that are not in `known`, in document
    /// order.
    pub fn unknown_children<'a>(&'a self, known: &'a [&str]) -> impl Iterator<Item = &'a str> + 'a {
        self.children.iter().map(|child| child.name.as_str()).filter(move |name| !known.contains(name))
    }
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
    fn elements_are_found_by_path_and_spelling() {
        let tree =
            node("Bal", vec![node("Tp", vec![node("CdOrPrtry", vec![leaf("Cd", " OPBD ")])]), leaf("Amt", "1.00")]);
        assert_eq!(tree.value_at(&["Tp", "CdOrPrtry", "Cd"]), Some("OPBD"));
        assert_eq!(tree.value_at(&["Tp", "Cd"]), None);
        assert_eq!(tree.value_at_any(&[&["BICFI"], &["Amt"]]), Some("1.00"));
        assert_eq!(leaf("Nm", "  ").value(), None);
        assert_eq!(tree.unknown_children(&["Tp"]).collect::<Vec<_>>(), ["Amt"]);
    }
}
