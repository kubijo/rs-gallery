//! Markdown parsed to the tree prose is drawn from.

use markdown::mdast::{self, Node};

/// The tree of `text`, with the indentation its lines share
/// taken off first: four leading spaces are a code block in Markdown,
/// and prose is written indented with the code around it.
pub(super) fn parse(text: &str) -> Option<mdast::Root> {
    let flush = textwrap::dedent(text);
    let mut options = markdown::ParseOptions::gfm();
    options.constructs.math_text = true;
    options.constructs.math_flow = true;
    match markdown::to_mdast(&flush, &options) {
        Ok(Node::Root(mut root)) => {
            let mut urls = std::collections::HashMap::new();
            defined(&root.children, &mut urls);
            refer(&mut root.children, &urls);
            Some(root)
        }
        _ => None,
    }
}

/// Where each `[label]: url` under `nodes` points,
/// by its identifier; the first to define one wins.
fn defined(nodes: &[Node], urls: &mut std::collections::HashMap<String, String>) {
    for node in nodes {
        if let Node::Definition(definition) = node {
            urls.entry(definition.identifier.clone())
                .or_insert_with(|| definition.url.clone());
        }
        if let Some(children) = node.children() {
            defined(children, urls);
        }
    }
}

/// Turn what refers elsewhere in the text into what it would be written out:
/// `[text][label]` into a link, `![alt][label]` into its text,
/// and a footnote's mark and its note into their label in brackets.
fn refer(nodes: &mut [Node], urls: &std::collections::HashMap<String, String>) {
    let text = |value: String| {
        Node::Text(mdast::Text {
            value,
            position: None,
        })
    };
    let mark = |label: &Option<String>, identifier: &str| {
        format!("[{}]", label.as_deref().unwrap_or(identifier))
    };
    for node in nodes {
        if let Some(children) = node.children_mut() {
            refer(children, urls);
        }
        let written_out = match node {
            Node::LinkReference(link) => urls.get(&link.identifier).map(|url| {
                Node::Link(mdast::Link {
                    children: std::mem::take(&mut link.children),
                    position: None,
                    url: url.clone(),
                    title: None,
                })
            }),
            Node::ImageReference(image) => Some(text(image.alt.clone())),
            Node::FootnoteReference(note) => Some(text(mark(&note.label, &note.identifier))),
            Node::FootnoteDefinition(note) => {
                let mark = text(mark(&note.label, &note.identifier) + " ");
                match note.children.first_mut() {
                    Some(Node::Paragraph(first)) => first.children.insert(0, mark),
                    _ => note.children.insert(0, mark),
                }
                None
            }
            _ => None,
        };
        if let Some(written_out) = written_out {
            *node = written_out;
        }
    }
}

#[cfg(test)]
mod tests {
    use egui_kittest::kittest::Queryable as _;
    use indoc::indoc;

    use super::*;
    use crate::prose::testing::{drawn, opened_by_a_click};

    #[test]
    fn prose_indented_with_its_code_reads_as_prose() {
        let indented = "
            ## A heading

            A paragraph, four spaces and more from the margin.
        ";
        let root = parse(indented).expect("a tree");
        let kinds: Vec<&str> = root
            .children
            .iter()
            .map(|node| match node {
                Node::Heading(_) => "heading",
                Node::Paragraph(_) => "paragraph",
                Node::Code(_) => "code",
                _ => "other",
            })
            .collect();
        assert_eq!(kinds, ["heading", "paragraph"]);
    }

    #[test]
    fn what_refers_elsewhere_in_the_text_is_drawn_written_out() {
        let mut harness = drawn(indoc! {"
            See [the guide][g] and ![a diagram][d], as noted.[^1]

            [g]: https://example.com/guide
            [d]: https://example.com/diagram.png

            [^1]: The note itself.
        "});
        harness.get_by_label("a diagram");
        harness.get_by_label("The note itself.");
        assert_eq!(
            harness.query_all_by_label_contains("[1]").count(),
            2,
            "the footnote's mark where it is referred to, and again before its note"
        );
        let link = harness.get_by_label("the guide").rect().center();
        assert_eq!(
            opened_by_a_click(&mut harness, link),
            ["https://example.com/guide"]
        );
    }
}
