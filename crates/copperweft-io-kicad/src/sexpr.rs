//! Reads S-expressions. Every KiCad file has this form.
//!
//! # It only builds a tree
//!
//! It attaches no meaning. It goes as far as turning
//! `(pad "1" smd rect (at 0 0) ...)` into "the name `pad` and the sequence of
//! its contents". What to read from that is up to the caller.

use copperweft_units::Nm;

/// One element of an S-expression.
#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    /// A bare word, such as `smd`, `rect` or `0.5`.
    Atom(String),
    /// A quoted string. **It is kept distinct from a bare word** — a
    /// footprint name can contain spaces and parentheses.
    Text(String),
    List(Vec<Node>),
}

impl Node {
    /// Whether this is a list whose head is `name`.
    pub fn is(&self, name: &str) -> bool {
        matches!(self, Node::List(items) if matches!(items.first(), Some(Node::Atom(head)) if head == name))
    }

    pub fn items(&self) -> &[Node] {
        match self {
            Node::List(items) => items,
            _ => &[],
        }
    }

    /// Every list named `name` directly below.
    pub fn all(&self, name: &str) -> impl Iterator<Item = &Node> {
        self.items().iter().filter(move |node| node.is(name))
    }

    /// The first list named `name` directly below.
    pub fn get(&self, name: &str) -> Option<&Node> {
        self.all(name).next()
    }

    /// The content as a word or a string.
    pub fn word(&self) -> Option<&str> {
        match self {
            Node::Atom(value) | Node::Text(value) => Some(value),
            Node::List(_) => None,
        }
    }

    /// Item `index` of `(name a b c)` (counting `name` as 0) as a number.
    ///
    /// **Use it only for ratios and angles.** Lengths are read with
    /// [`Self::length`].
    pub fn number(&self, index: usize) -> Option<f64> {
        self.items().get(index)?.word()?.parse().ok()
    }

    /// Reads item `index` **exactly** as a length in mm.
    ///
    /// # Why it does not go through f64
    ///
    /// This design holds coordinates as integer nanometres and keeps floating
    /// point out of the internal representation (DESIGN.md, "Units and
    /// coordinates"; determinism depends on it).
    /// A KiCad file holds mm as a **decimal string**, so reading the string
    /// as it is causes no rounding.
    /// A path that turns `"0.0254"` into an f64, multiplies by 1e6 and
    /// rounds would break that assumption in that one place.
    pub fn length(&self, index: usize) -> Option<Nm> {
        copperweft_units::mm(self.items().get(index)?.word()?).ok()
    }
}

/// Turns a string into a tree. **It stops where it cannot read** — returning
/// a tree that was read only part of the way would make a part with pieces
/// missing be treated as a correct one.
pub fn parse(text: &str) -> Result<Node, String> {
    parse_document(text, false)
}

pub(super) fn parse_document(text: &str, strict: bool) -> Result<Node, String> {
    let bytes: Vec<char> = text.chars().collect();
    let mut at = 0usize;
    skip_space(&bytes, &mut at);
    let node = parse_node(&bytes, &mut at, 0)?;
    skip_space(&bytes, &mut at);
    if strict && at != bytes.len() {
        return Err("unexpected data after the closing parenthesis".into());
    }
    Ok(node)
}

fn skip_space(bytes: &[char], at: &mut usize) {
    while *at < bytes.len() {
        if bytes[*at].is_whitespace() {
            *at += 1;
        } else if bytes[*at] == '#' {
            while *at < bytes.len() && bytes[*at] != '\n' {
                *at += 1;
            }
        } else {
            break;
        }
    }
}

fn parse_node(bytes: &[char], at: &mut usize, depth: usize) -> Result<Node, String> {
    if depth > 128 {
        return Err("S-expression nesting too deep".into());
    }
    skip_space(bytes, at);
    if *at >= bytes.len() {
        return Err("the text ends partway through".into());
    }
    match bytes[*at] {
        '(' => {
            *at += 1;
            let mut items = Vec::new();
            loop {
                skip_space(bytes, at);
                if *at >= bytes.len() {
                    return Err("a closing parenthesis is missing".into());
                }
                if bytes[*at] == ')' {
                    *at += 1;
                    return Ok(Node::List(items));
                }
                items.push(parse_node(bytes, at, depth + 1)?);
            }
        }
        '"' => {
            *at += 1;
            let mut out = String::new();
            while *at < bytes.len() {
                match bytes[*at] {
                    '\\' if *at + 1 < bytes.len() => {
                        // KiCad writes a line break and a tab as `\n` / `\t`. **Taking
                        // the letter as it is would turn a line break in a description
                        // into `n`.** Anything else is the next character itself.
                        out.push(match bytes[*at + 1] {
                            'n' => '\n',
                            'r' => '\r',
                            't' => '\t',
                            other => other,
                        });
                        *at += 2;
                    }
                    '"' => {
                        *at += 1;
                        return Ok(Node::Text(out));
                    }
                    other => {
                        out.push(other);
                        *at += 1;
                    }
                }
            }
            Err("a quotation mark is not closed".into())
        }
        ')' => Err("a closing parenthesis with nothing open".into()),
        _ => {
            let start = *at;
            while *at < bytes.len()
                && !bytes[*at].is_whitespace()
                && bytes[*at] != '('
                && bytes[*at] != ')'
            {
                *at += 1;
            }
            Ok(Node::Atom(bytes[start..*at].iter().collect()))
        }
    }
}

/// Makes a quoted string. When [`parse`] reads it back it gives the same string.
pub(crate) fn quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for letter in text.chars() {
        match letter {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

impl Node {
    fn write_indented(&self, f: &mut core::fmt::Formatter<'_>, depth: usize) -> core::fmt::Result {
        match self {
            Node::Atom(value) => f.write_str(value),
            Node::Text(value) => f.write_str(&quoted(value)),
            Node::List(items) => {
                f.write_str("(")?;
                // Only something whose children hold lists is split over lines.
                // Giving even leaves such as `(at 1 2)` a line each would make
                // it too long for a person to read.
                let nested = items.iter().any(|item| {
                    item.items()
                        .iter()
                        .any(|inner| matches!(inner, Node::List(_)))
                });
                for (index, item) in items.iter().enumerate() {
                    if matches!(item, Node::List(_)) && nested {
                        writeln!(f)?;
                        write!(f, "{:width$}", "", width = (depth + 1) * 2)?;
                    } else if index > 0 {
                        f.write_str(" ")?;
                    }
                    item.write_indented(f, depth + 1)?;
                }
                if nested {
                    writeln!(f)?;
                    write!(f, "{:width$}", "", width = depth * 2)?;
                }
                f.write_str(")")
            }
        }
    }
}

/// Writes it back as an S-expression. **The inverse of [`parse`].**
///
/// Used to copy an imported library out without going through the model.
/// Going through the model would drop what the model does not hold (arcs,
/// text positions, pin decorations).
impl core::fmt::Display for Node {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        self.write_indented(f, 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tree_written_back_reads_as_the_same_tree() {
        let text = "(symbol \"A \\\"b\\\" \\\\ c\" (pin input line (at 0 -2.54 0) \
                    (name \"line\\nbreak\" (effects (font (size 1.27 1.27))))) (empty) leaf)";
        let node = parse(text).expect("cannot be read");
        assert_eq!(node.items()[1].word(), Some("A \"b\" \\ c"));
        let again = parse(&node.to_string()).expect("what was written cannot be read");
        assert_eq!(again, node);
    }

    #[test]
    fn newline_escapes_become_newlines() {
        let node = parse(r#"(descr "a\nb\tc")"#).expect("cannot be read");
        assert_eq!(node.items()[1].word(), Some("a\nb\tc"));
    }

    #[test]
    fn a_flat_list_reads() {
        let node = parse("(at 1 -2.5)").expect("cannot be read");
        assert!(node.is("at"));
        assert_eq!(node.number(1), Some(1.0));
        assert_eq!(node.number(2), Some(-2.5));
    }

    #[test]
    fn nesting_reads() {
        let node = parse("(pad \"1\" smd rect (at 0 0) (size 1 2))").expect("cannot be read");
        assert!(node.is("pad"));
        assert_eq!(node.items()[1].word(), Some("1"));
        assert_eq!(node.get("size").and_then(|n| n.number(2)), Some(2.0));
    }

    /// **Quoted text is kept distinct from a bare word.** Names contain
    /// spaces and parentheses.
    #[test]
    fn quoted_text_keeps_its_spaces() {
        let node = parse(r#"(footprint "R 0603 (big)")"#).expect("cannot be read");
        assert_eq!(node.items()[1], Node::Text("R 0603 (big)".into()));
    }

    #[test]
    fn escapes_survive() {
        let node = parse(r#"(descr "a \"b\" c")"#).expect("cannot be read");
        assert_eq!(node.items()[1].word(), Some(r#"a "b" c"#));
    }

    /// **It stops where it cannot read.** Returning a tree that was read only
    /// part of the way would make a part with pieces missing be treated as a
    /// correct one.
    #[test]
    fn a_broken_file_is_refused() {
        assert!(parse("(pad \"1\"").is_err());
        assert!(parse(")").is_err());
        assert!(parse("").is_err());
    }

    #[test]
    fn comments_are_skipped() {
        let node = parse("(at # this is a note\n 1 2)").expect("cannot be read");
        assert_eq!(node.number(1), Some(1.0));
    }
}
