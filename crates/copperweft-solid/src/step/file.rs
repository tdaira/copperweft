//! The text of a STEP file (ISO 10303-21) as numbered records.
//!
//! A record is `#12 = CIRCLE('', #11, 0.5);`, or several typed parts in one
//! pair of brackets (`#12 = ( BOUNDED_CURVE() B_SPLINE_CURVE(…) … );`), which
//! is how a rational spline is written.
//!
//! **Only the shape of the text is read here.** What a record means is the
//! business of the modules that ask for it.

use std::collections::HashMap;

/// One argument of a record.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Value {
    /// `#12`
    Ref(u32),
    Number(f64),
    /// `'text'`
    Text(String),
    /// `.T.`, `.UNSPECIFIED.` — without the dots.
    Word(String),
    List(Vec<Value>),
    /// `LENGTH_MEASURE(0.01)`
    Typed(String, Vec<Value>),
    /// `$` (not given) or `*` (derived).
    Unset,
}

impl Value {
    pub(super) fn id(&self) -> Option<u32> {
        match self {
            Value::Ref(id) => Some(*id),
            _ => None,
        }
    }

    pub(super) fn number(&self) -> Option<f64> {
        match self {
            Value::Number(number) => Some(*number),
            Value::Typed(_, inner) => inner.first().and_then(Value::number),
            _ => None,
        }
    }

    pub(super) fn list(&self) -> &[Value] {
        match self {
            Value::List(items) => items,
            _ => &[],
        }
    }

    pub(super) fn word(&self) -> Option<&str> {
        match self {
            Value::Word(word) => Some(word),
            _ => None,
        }
    }

    pub(super) fn text(&self) -> Option<&str> {
        match self {
            Value::Text(text) => Some(text),
            _ => None,
        }
    }

    /// `.T.` is true; anything else is not.
    pub(super) fn truth(&self) -> bool {
        self.word() == Some("T")
    }

    /// The numbers of a list of numbers.
    pub(super) fn numbers(&self) -> Vec<f64> {
        self.list().iter().filter_map(Value::number).collect()
    }

    /// The records a list of references points at.
    pub(super) fn ids(&self) -> Vec<u32> {
        self.list().iter().filter_map(Value::id).collect()
    }
}

/// A typed part of a record: the name and the arguments.
pub(super) type Part = (String, Vec<Value>);

/// Every record of a file, by its number.
#[derive(Debug, Default)]
pub(super) struct File {
    records: HashMap<u32, Vec<Part>>,
}

impl File {
    /// Reads the text. **A record that cannot be read is an error**, not a
    /// hole: a model with faces missing would be shown as if it were whole.
    pub(super) fn parse(text: &str) -> Result<Self, String> {
        let mut cursor = Cursor {
            bytes: text.as_bytes(),
            at: 0,
        };
        let mut records = HashMap::new();
        loop {
            cursor.skip_space();
            let Some(byte) = cursor.peek() else {
                break;
            };
            if byte == b'#' {
                let id = cursor.reference()?;
                cursor.skip_space();
                cursor.expect(b'=')?;
                cursor.skip_space();
                let parts = if cursor.peek() == Some(b'(') {
                    cursor.at += 1;
                    let mut parts = Vec::new();
                    loop {
                        cursor.skip_space();
                        if cursor.peek() == Some(b')') {
                            cursor.at += 1;
                            break;
                        }
                        parts.push(cursor.part()?);
                    }
                    parts
                } else {
                    vec![cursor.part()?]
                };
                cursor.skip_space();
                cursor.expect(b';')?;
                records.insert(id, parts);
            } else {
                // The header, and the lines that open and close a section.
                cursor.skip_statement();
            }
        }
        Ok(Self { records })
    }

    /// The arguments of the part named `name` of record `id`.
    pub(super) fn part(&self, id: u32, name: &str) -> Option<&[Value]> {
        self.records
            .get(&id)?
            .iter()
            .find(|(kind, _)| kind == name)
            .map(|(_, arguments)| arguments.as_slice())
    }

    /// The parts of record `id`. Empty when there is no such record.
    pub(super) fn parts(&self, id: u32) -> &[Part] {
        self.records.get(&id).map_or(&[], Vec::as_slice)
    }

    /// The name of record `id` when it is a plain record (one part).
    pub(super) fn kind(&self, id: u32) -> &str {
        match self.parts(id) {
            [(kind, _)] => kind,
            _ => "",
        }
    }

    /// Every record, in the order of their numbers — **the same order every
    /// time**, so that the same file always gives the same triangles.
    pub(super) fn ids(&self) -> Vec<u32> {
        let mut ids: Vec<u32> = self.records.keys().copied().collect();
        ids.sort_unstable();
        ids
    }
}

struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Cursor<'_> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    fn fail<T>(&self, what: &str) -> Result<T, String> {
        Err(format!("{what} at byte {}", self.at))
    }

    fn expect(&mut self, byte: u8) -> Result<(), String> {
        if self.peek() == Some(byte) {
            self.at += 1;
            Ok(())
        } else {
            self.fail(&format!("expected `{}`", char::from(byte)))
        }
    }

    /// Past white space and `/* comments */`.
    fn skip_space(&mut self) {
        loop {
            match self.peek() {
                Some(byte) if byte.is_ascii_whitespace() => self.at += 1,
                Some(b'/') if self.bytes.get(self.at + 1) == Some(&b'*') => {
                    self.at += 2;
                    while self.at < self.bytes.len()
                        && !(self.bytes[self.at] == b'*'
                            && self.bytes.get(self.at + 1) == Some(&b'/'))
                    {
                        self.at += 1;
                    }
                    self.at = (self.at + 2).min(self.bytes.len());
                }
                _ => return,
            }
        }
    }

    /// Past the next `;` that is not inside a string or a comment.
    fn skip_statement(&mut self) {
        loop {
            self.skip_space();
            match self.peek() {
                None => return,
                Some(b';') => {
                    self.at += 1;
                    return;
                }
                Some(b'\'') => {
                    self.string();
                }
                Some(_) => self.at += 1,
            }
        }
    }

    /// `#12`, with the cursor on the `#`.
    fn reference(&mut self) -> Result<u32, String> {
        self.at += 1;
        let start = self.at;
        while self.peek().is_some_and(|byte| byte.is_ascii_digit()) {
            self.at += 1;
        }
        core::str::from_utf8(&self.bytes[start..self.at])
            .ok()
            .and_then(|digits| digits.parse().ok())
            .map_or_else(|| self.fail("a record number was expected"), Ok)
    }

    /// `'text'`, with the cursor on the opening quote. A quote inside is
    /// written twice.
    fn string(&mut self) -> String {
        self.at += 1;
        let mut out = Vec::new();
        while let Some(byte) = self.peek() {
            self.at += 1;
            if byte == b'\'' {
                if self.peek() == Some(b'\'') {
                    self.at += 1;
                } else {
                    break;
                }
            }
            out.push(byte);
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    fn name(&mut self) -> String {
        let start = self.at;
        while self
            .peek()
            .is_some_and(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
        {
            self.at += 1;
        }
        String::from_utf8_lossy(&self.bytes[start..self.at]).into_owned()
    }

    /// `NAME(arguments)`.
    fn part(&mut self) -> Result<Part, String> {
        let name = self.name();
        if name.is_empty() {
            return self.fail("a record name was expected");
        }
        self.skip_space();
        Ok((name, self.list()?))
    }

    /// `(a, b, c)`, with the cursor on the opening bracket.
    fn list(&mut self) -> Result<Vec<Value>, String> {
        self.expect(b'(')?;
        let mut items = Vec::new();
        loop {
            self.skip_space();
            match self.peek() {
                None => return self.fail("the file ends inside a list"),
                Some(b')') => {
                    self.at += 1;
                    return Ok(items);
                }
                Some(b',') => self.at += 1,
                Some(_) => items.push(self.value()?),
            }
        }
    }

    fn value(&mut self) -> Result<Value, String> {
        match self.peek() {
            Some(b'#') => self.reference().map(Value::Ref),
            Some(b'\'') => Ok(Value::Text(self.string())),
            Some(b'(') => self.list().map(Value::List),
            Some(b'$' | b'*') => {
                self.at += 1;
                Ok(Value::Unset)
            }
            Some(b'.') => {
                self.at += 1;
                let word = self.name();
                self.expect(b'.')?;
                Ok(Value::Word(word))
            }
            Some(byte) if byte.is_ascii_digit() || byte == b'-' || byte == b'+' => {
                let start = self.at;
                while self.peek().is_some_and(|byte| {
                    byte.is_ascii_digit() || matches!(byte, b'-' | b'+' | b'.' | b'E' | b'e')
                }) {
                    self.at += 1;
                }
                core::str::from_utf8(&self.bytes[start..self.at])
                    .ok()
                    .and_then(|digits| digits.parse().ok())
                    .map_or_else(
                        || self.fail("a number was expected"),
                        |n| Ok(Value::Number(n)),
                    )
            }
            Some(byte) if byte.is_ascii_alphabetic() => {
                let name = self.name();
                self.skip_space();
                if self.peek() == Some(b'(') {
                    Ok(Value::Typed(name, self.list()?))
                } else {
                    Ok(Value::Word(name))
                }
            }
            _ => self.fail("a value was expected"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_are_read_by_number() {
        let file = File::parse(
            "ISO-10303-21;\nHEADER;\nFILE_NAME('a; b', 'it''s');\nENDSEC;\nDATA;\n\
             #1 = CARTESIAN_POINT('', (0., -1.5E-01, 2));\n\
             /* a comment; with a semicolon */\n\
             #2=CIRCLE('',#1,0.5);\n\
             #3 = ( BOUNDED_CURVE() B_SPLINE_CURVE(2,(#1,#1),.UNSPECIFIED.,.F.,.T.) );\n\
             #4 = UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-07),#2,$,*);\n\
             ENDSEC;\nEND-ISO-10303-21;\n",
        )
        .expect("cannot be read");
        assert_eq!(file.ids(), vec![1, 2, 3, 4]);
        let point = file.part(1, "CARTESIAN_POINT").expect("the point");
        assert_eq!(point[1].numbers(), vec![0.0, -0.15, 2.0]);
        let circle = file.part(2, "CIRCLE").expect("the circle");
        assert_eq!(circle[1].id(), Some(1));
        assert_eq!(circle[2].number(), Some(0.5));
        assert_eq!(file.kind(2), "CIRCLE");
        // Several parts in one record: each is found by its name.
        assert_eq!(file.kind(3), "");
        let spline = file.part(3, "B_SPLINE_CURVE").expect("the spline part");
        assert_eq!(spline[0].number(), Some(2.0));
        assert_eq!(spline[1].ids(), vec![1, 1]);
        assert!(!spline[3].truth());
        assert!(spline[4].truth());
        let measure = file.part(4, "UNCERTAINTY_MEASURE_WITH_UNIT").expect("it");
        assert_eq!(measure[0].number(), Some(1e-7));
        assert_eq!(measure[2], Value::Unset);
    }

    #[test]
    fn a_record_cut_short_is_refused() {
        assert!(File::parse("DATA;\n#1 = CIRCLE('', #2, 0.5").is_err());
        assert!(File::parse("DATA;\n#1 = CIRCLE('', #2, 0.5;").is_err());
    }
}
