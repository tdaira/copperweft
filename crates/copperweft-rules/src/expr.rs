//! Rule conditions.
//!
//! Interprets the condition from DESIGN.md, "Design rules":
//!
//! ```text
//! (condition "A.insideArea('ANTENNA_KEEPOUT') && A.NetClass != 'RF_50R'")
//! ```
//!
//! The notation follows KiCad's custom rule DSL, and **it is what lets a rule
//! such as "forbid copper other than RF in the antenna area" be written declaratively**.
//!
//! With [`Property::NetRole`] a condition can be written by **the net's role** instead of a class name.
//!
//! ```text
//! (condition "A.NetRole == 'power_switch_node' && B.NetRole == 'analog_sense'")
//! ```
//!
//! This is also the form [`crate::RolePolicy`] generates from roles automatically.
//!
//! There are two subjects: `A` (the object being judged) and `B` (the other object).
//! In a rule that is not a pair constraint, `B` does not exist.

use core::fmt;

use copperweft_model::NetRole;

use crate::constraint::ItemKind;

/// The tree of a condition.
#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    /// Always true. The case where no condition was written.
    Always,
    Not(Box<Expr>),
    And(Box<Expr>, Box<Expr>),
    Or(Box<Expr>, Box<Expr>),
    Compare {
        left: Value,
        op: CompareOp,
        right: Value,
    },
    /// A predicate such as `A.insideArea('NAME')`.
    Predicate {
        subject: Subject,
        call: Predicate,
    },
}

/// What is being judged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Subject {
    /// The object being judged.
    A,
    /// The other object of the pair.
    B,
}

impl Subject {
    const fn name(self) -> &'static str {
        match self {
            Subject::A => "A",
            Subject::B => "B",
        }
    }
}

/// A value on the left or right of a comparison.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// A property reference such as `A.NetClass`.
    Property {
        subject: Subject,
        name: Property,
    },
    Text(String),
    Number(f64),
}

/// The properties that can be referred to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Property {
    NetClass,
    NetName,
    /// The net's role (`copperweft_model::NetRole`).
    ///
    /// **A concept that comes before the class.** `A.NetClass == 'RF_50R'` only
    /// says "someone put this net in RF_50R", whereas `A.NetRole == 'rf'` says
    /// "this is RF". The role does not change when the settings are rebuilt or
    /// the class is renamed.
    NetRole,
    Type,
    Layer,
    Side,
}

impl Property {
    fn parse(name: &str) -> Option<Self> {
        match name {
            "NetClass" => Some(Property::NetClass),
            "NetName" | "Net" => Some(Property::NetName),
            "NetRole" | "Role" => Some(Property::NetRole),
            "Type" => Some(Property::Type),
            "Layer" => Some(Property::Layer),
            "Side" => Some(Property::Side),
            _ => None,
        }
    }

    const fn name(self) -> &'static str {
        match self {
            Property::NetClass => "NetClass",
            Property::NetName => "NetName",
            Property::NetRole => "NetRole",
            Property::Type => "Type",
            Property::Layer => "Layer",
            Property::Side => "Side",
        }
    }
}

/// Predicates about areas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Predicate {
    /// The centre is inside the area.
    InsideArea(String),
    /// Completely contained in the area.
    EnclosedByArea(String),
    /// Overlaps the area at all.
    IntersectsArea(String),
    /// Belongs to the named component.
    MemberOf(String),
}

impl Predicate {
    const fn function(&self) -> &'static str {
        match self {
            Predicate::InsideArea(_) => "insideArea",
            Predicate::EnclosedByArea(_) => "enclosedByArea",
            Predicate::IntersectsArea(_) => "intersectsArea",
            Predicate::MemberOf(_) => "memberOf",
        }
    }

    pub fn argument(&self) -> &str {
        match self {
            Predicate::InsideArea(s)
            | Predicate::EnclosedByArea(s)
            | Predicate::IntersectsArea(s)
            | Predicate::MemberOf(s) => s,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompareOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl CompareOp {
    const fn symbol(self) -> &'static str {
        match self {
            CompareOp::Eq => "==",
            CompareOp::Ne => "!=",
            CompareOp::Lt => "<",
            CompareOp::Le => "<=",
            CompareOp::Gt => ">",
            CompareOp::Ge => ">=",
        }
    }
}

/// The state of an object that conditions refer to. Prepared by the evaluating side.
#[derive(Debug, Clone, Default)]
pub struct ItemContext {
    pub net_class: Option<String>,
    pub net_name: Option<String>,
    /// The role of the net this object is on.
    ///
    /// **[`NetRole::Unknown`] and "no role" are distinguished.** Copper connected
    /// to no net (markings on the board outline and the like) is `None`. A net that
    /// exists but is unclassified is `Some(NetRole::Unknown)`. Applying role rules
    /// to the former is meaningless.
    pub net_role: Option<NetRole>,
    pub kind: Option<ItemKind>,
    pub layer: Option<String>,
    pub side: Option<String>,
    /// The names of the areas this object's centre is inside.
    pub inside_areas: Vec<String>,
    /// The names of the areas that contain this object entirely.
    pub enclosing_areas: Vec<String>,
    /// The names of the areas this object overlaps.
    pub intersecting_areas: Vec<String>,
    /// The reference designator of the component it belongs to.
    pub component: Option<String>,
}

impl ItemContext {
    pub fn with_net_class(mut self, class: impl Into<String>) -> Self {
        self.net_class = Some(class.into());
        self
    }

    pub fn with_net(mut self, net: impl Into<String>) -> Self {
        self.net_name = Some(net.into());
        self
    }

    pub fn with_role(mut self, role: NetRole) -> Self {
        self.net_role = Some(role);
        self
    }

    pub fn with_kind(mut self, kind: ItemKind) -> Self {
        self.kind = Some(kind);
        self
    }

    /// Records that the object is inside an area. With `enclosing`, it is completely contained.
    pub fn inside(mut self, area: impl Into<String>, enclosing: bool) -> Self {
        let area = area.into();
        self.intersecting_areas.push(area.clone());
        if enclosing {
            self.enclosing_areas.push(area.clone());
        }
        self.inside_areas.push(area);
        self
    }

    fn property(&self, name: Property) -> Option<&str> {
        match name {
            Property::NetClass => self.net_class.as_deref(),
            Property::NetName => self.net_name.as_deref(),
            Property::NetRole => self.net_role.map(NetRole::name),
            Property::Type => self.kind.map(ItemKind::name),
            Property::Layer => self.layer.as_deref(),
            Property::Side => self.side.as_deref(),
        }
    }
}

/// The two objects used in an evaluation.
#[derive(Debug, Clone, Default)]
pub struct EvalContext {
    pub a: ItemContext,
    pub b: Option<ItemContext>,
}

impl EvalContext {
    pub fn single(a: ItemContext) -> Self {
        Self { a, b: None }
    }

    pub fn pair(a: ItemContext, b: ItemContext) -> Self {
        Self { a, b: Some(b) }
    }

    fn item(&self, subject: Subject) -> Option<&ItemContext> {
        match subject {
            Subject::A => Some(&self.a),
            Subject::B => self.b.as_ref(),
        }
    }
}

impl Expr {
    /// Evaluates the condition.
    ///
    /// When what is referred to does not exist (looking at `B.NetClass` when there is no `B`,
    /// and the like), the result is **false**. "Do not apply when information is missing" is
    /// safer than imposing an overly strict rule by mistake.
    pub fn eval(&self, context: &EvalContext) -> bool {
        match self {
            Expr::Always => true,
            Expr::Not(inner) => !inner.eval(context),
            Expr::And(left, right) => left.eval(context) && right.eval(context),
            Expr::Or(left, right) => left.eval(context) || right.eval(context),
            Expr::Compare { left, op, right } => compare(left, *op, right, context),
            Expr::Predicate { subject, call } => {
                let Some(item) = context.item(*subject) else {
                    return false;
                };
                let argument = call.argument();
                match call {
                    Predicate::InsideArea(_) => item.inside_areas.iter().any(|a| a == argument),
                    Predicate::EnclosedByArea(_) => {
                        item.enclosing_areas.iter().any(|a| a == argument)
                    }
                    Predicate::IntersectsArea(_) => {
                        item.intersecting_areas.iter().any(|a| a == argument)
                    }
                    Predicate::MemberOf(_) => item.component.as_deref() == Some(argument),
                }
            }
        }
    }

    /// Collects the area names referred to. The DRC uses this to prepare area tests in advance.
    pub fn referenced_areas(&self) -> Vec<&str> {
        let mut out = Vec::new();
        self.collect_areas(&mut out);
        out.sort_unstable();
        out.dedup();
        out
    }

    fn collect_areas<'a>(&'a self, out: &mut Vec<&'a str>) {
        match self {
            Expr::Always | Expr::Compare { .. } => {}
            Expr::Not(inner) => inner.collect_areas(out),
            Expr::And(left, right) | Expr::Or(left, right) => {
                left.collect_areas(out);
                right.collect_areas(out);
            }
            Expr::Predicate { call, .. } => {
                if !matches!(call, Predicate::MemberOf(_)) {
                    out.push(call.argument());
                }
            }
        }
    }
}

fn compare(left: &Value, op: CompareOp, right: &Value, context: &EvalContext) -> bool {
    // Numeric comparison when both are numbers, string comparison otherwise
    if let (Some(a), Some(b)) = (as_number(left, context), as_number(right, context)) {
        return match op {
            CompareOp::Eq => (a - b).abs() < f64::EPSILON,
            CompareOp::Ne => (a - b).abs() >= f64::EPSILON,
            CompareOp::Lt => a < b,
            CompareOp::Le => a <= b,
            CompareOp::Gt => a > b,
            CompareOp::Ge => a >= b,
        };
    }

    let (Some(a), Some(b)) = (as_text(left, context), as_text(right, context)) else {
        // One side cannot be resolved → do not apply
        return false;
    };
    match op {
        CompareOp::Eq => a == b,
        CompareOp::Ne => a != b,
        CompareOp::Lt => a < b,
        CompareOp::Le => a <= b,
        CompareOp::Gt => a > b,
        CompareOp::Ge => a >= b,
    }
}

fn as_number(value: &Value, _context: &EvalContext) -> Option<f64> {
    match value {
        Value::Number(n) => Some(*n),
        Value::Text(_) | Value::Property { .. } => None,
    }
}

fn as_text<'a>(value: &'a Value, context: &'a EvalContext) -> Option<&'a str> {
    match value {
        Value::Text(s) => Some(s.as_str()),
        Value::Property { subject, name } => context.item(*subject)?.property(*name),
        Value::Number(_) => None,
    }
}

// ── Display (printed in a form that round-trips) ─────────────────────────

impl fmt::Display for Expr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Expr::Always => write!(f, "true"),
            Expr::Not(inner) => write!(f, "!({inner})"),
            Expr::And(left, right) => write!(f, "({left} && {right})"),
            Expr::Or(left, right) => write!(f, "({left} || {right})"),
            Expr::Compare { left, op, right } => {
                write!(f, "{left} {} {right}", op.symbol())
            }
            Expr::Predicate { subject, call } => write!(
                f,
                "{}.{}('{}')",
                subject.name(),
                call.function(),
                call.argument()
            ),
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Property { subject, name } => write!(f, "{}.{}", subject.name(), name.name()),
            Value::Text(s) => write!(f, "'{s}'"),
            Value::Number(n) => write!(f, "{n}"),
        }
    }
}

// ── Parsing ───────────────────────────────────

/// Why a condition could not be interpreted.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ExprError {
    #[error("at character {position}: unexpected character {found:?}")]
    UnexpectedChar { position: usize, found: char },
    #[error("at character {position}: expected {expected}")]
    Expected {
        position: usize,
        expected: &'static str,
    },
    #[error("the expression ends partway through")]
    UnexpectedEnd,
    #[error("at character {position}: unknown property {name:?}")]
    UnknownProperty { position: usize, name: String },
    #[error("at character {position}: unknown function {name:?}")]
    UnknownFunction { position: usize, name: String },
    #[error("extra input from character {position} onwards")]
    TrailingInput { position: usize },
}

/// Interprets a condition.
pub fn parse(source: &str) -> Result<Expr, ExprError> {
    let mut parser = Parser {
        bytes: source.as_bytes(),
        source,
        position: 0,
    };
    parser.skip_whitespace();
    if parser.position >= parser.bytes.len() {
        return Ok(Expr::Always);
    }
    let expr = parser.parse_or()?;
    parser.skip_whitespace();
    if parser.position < parser.bytes.len() {
        return Err(ExprError::TrailingInput {
            position: parser.position,
        });
    }
    Ok(expr)
}

struct Parser<'a> {
    bytes: &'a [u8],
    source: &'a str,
    position: usize,
}

impl<'a> Parser<'a> {
    fn skip_whitespace(&mut self) {
        while self.position < self.bytes.len() && self.bytes[self.position].is_ascii_whitespace() {
            self.position += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.position).copied()
    }

    fn eat(&mut self, text: &str) -> bool {
        self.skip_whitespace();
        if self.source[self.position..].starts_with(text) {
            self.position += text.len();
            true
        } else {
            false
        }
    }

    fn parse_or(&mut self) -> Result<Expr, ExprError> {
        let mut left = self.parse_and()?;
        while self.eat("||") {
            let right = self.parse_and()?;
            left = Expr::Or(Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_and(&mut self) -> Result<Expr, ExprError> {
        let mut left = self.parse_unary()?;
        while self.eat("&&") {
            let right = self.parse_unary()?;
            left = Expr::And(Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<Expr, ExprError> {
        self.skip_whitespace();
        // Make sure the `!` is not directly followed by `=`, so it is not confused with `!=`
        if self.peek() == Some(b'!') && self.bytes.get(self.position + 1) != Some(&b'=') {
            self.position += 1;
            return Ok(Expr::Not(Box::new(self.parse_unary()?)));
        }
        self.parse_primary()
    }

    fn parse_primary(&mut self) -> Result<Expr, ExprError> {
        self.skip_whitespace();
        if self.eat("(") {
            let inner = self.parse_or()?;
            if !self.eat(")") {
                return Err(ExprError::Expected {
                    position: self.position,
                    expected: "')'",
                });
            }
            return Ok(inner);
        }
        if self.eat("true") {
            return Ok(Expr::Always);
        }

        // The `A.foo` form. Either a property reference or a predicate call.
        let subject = self.parse_subject()?;
        if !self.eat(".") {
            return Err(ExprError::Expected {
                position: self.position,
                expected: "'.'",
            });
        }
        let name_start = self.position;
        let name = self.parse_identifier()?;

        if self.peek() == Some(b'(') {
            self.position += 1;
            let argument = self.parse_string()?;
            if !self.eat(")") {
                return Err(ExprError::Expected {
                    position: self.position,
                    expected: "')'",
                });
            }
            let call = match name.as_str() {
                "insideArea" => Predicate::InsideArea(argument),
                "enclosedByArea" => Predicate::EnclosedByArea(argument),
                "intersectsArea" => Predicate::IntersectsArea(argument),
                "memberOf" => Predicate::MemberOf(argument),
                _ => {
                    return Err(ExprError::UnknownFunction {
                        position: name_start,
                        name,
                    });
                }
            };
            return Ok(Expr::Predicate { subject, call });
        }

        let property = Property::parse(&name).ok_or(ExprError::UnknownProperty {
            position: name_start,
            name: name.clone(),
        })?;
        let left = Value::Property {
            subject,
            name: property,
        };
        let op = self.parse_operator()?;
        let right = self.parse_value()?;
        Ok(Expr::Compare { left, op, right })
    }

    fn parse_subject(&mut self) -> Result<Subject, ExprError> {
        self.skip_whitespace();
        match self.peek() {
            Some(b'A') => {
                self.position += 1;
                Ok(Subject::A)
            }
            Some(b'B') => {
                self.position += 1;
                Ok(Subject::B)
            }
            Some(found) => Err(ExprError::UnexpectedChar {
                position: self.position,
                found: char::from(found),
            }),
            None => Err(ExprError::UnexpectedEnd),
        }
    }

    fn parse_identifier(&mut self) -> Result<String, ExprError> {
        let start = self.position;
        while self
            .peek()
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == b'_')
        {
            self.position += 1;
        }
        if start == self.position {
            return Err(ExprError::Expected {
                position: start,
                expected: "an identifier",
            });
        }
        Ok(self.source[start..self.position].to_owned())
    }

    fn parse_operator(&mut self) -> Result<CompareOp, ExprError> {
        self.skip_whitespace();
        for (text, op) in [
            ("==", CompareOp::Eq),
            ("!=", CompareOp::Ne),
            ("<=", CompareOp::Le),
            (">=", CompareOp::Ge),
            ("<", CompareOp::Lt),
            (">", CompareOp::Gt),
        ] {
            if self.eat(text) {
                return Ok(op);
            }
        }
        Err(ExprError::Expected {
            position: self.position,
            expected: "a comparison operator",
        })
    }

    fn parse_value(&mut self) -> Result<Value, ExprError> {
        self.skip_whitespace();
        match self.peek() {
            Some(b'\'') | Some(b'"') => Ok(Value::Text(self.parse_string()?)),
            Some(b'A') | Some(b'B') => {
                let subject = self.parse_subject()?;
                if !self.eat(".") {
                    return Err(ExprError::Expected {
                        position: self.position,
                        expected: "'.'",
                    });
                }
                let start = self.position;
                let name = self.parse_identifier()?;
                let property = Property::parse(&name).ok_or(ExprError::UnknownProperty {
                    position: start,
                    name,
                })?;
                Ok(Value::Property {
                    subject,
                    name: property,
                })
            }
            Some(c) if c.is_ascii_digit() || c == b'-' => {
                let start = self.position;
                if self.peek() == Some(b'-') {
                    self.position += 1;
                }
                while self.peek().is_some_and(|c| c.is_ascii_digit() || c == b'.') {
                    self.position += 1;
                }
                self.source[start..self.position]
                    .parse()
                    .map(Value::Number)
                    .map_err(|_| ExprError::Expected {
                        position: start,
                        expected: "a number",
                    })
            }
            Some(found) => Err(ExprError::UnexpectedChar {
                position: self.position,
                found: char::from(found),
            }),
            None => Err(ExprError::UnexpectedEnd),
        }
    }

    fn parse_string(&mut self) -> Result<String, ExprError> {
        self.skip_whitespace();
        let quote = match self.peek() {
            Some(q @ (b'\'' | b'"')) => q,
            Some(found) => {
                return Err(ExprError::UnexpectedChar {
                    position: self.position,
                    found: char::from(found),
                });
            }
            None => return Err(ExprError::UnexpectedEnd),
        };
        self.position += 1;
        let start = self.position;
        while self.peek().is_some_and(|c| c != quote) {
            self.position += 1;
        }
        if self.peek().is_none() {
            return Err(ExprError::UnexpectedEnd);
        }
        let text = self.source[start..self.position].to_owned();
        self.position += 1;
        Ok(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eval(source: &str, context: &EvalContext) -> bool {
        parse(source).expect("should parse").eval(context)
    }

    #[test]
    fn empty_condition_is_always_true() {
        assert_eq!(parse("").unwrap(), Expr::Always);
        assert_eq!(parse("   ").unwrap(), Expr::Always);
        assert!(Expr::Always.eval(&EvalContext::default()));
    }

    #[test]
    fn property_comparison() {
        let context = EvalContext::single(ItemContext::default().with_net_class("RF_50R"));
        assert!(eval("A.NetClass == 'RF_50R'", &context));
        assert!(!eval("A.NetClass == 'Default'", &context));
        assert!(eval("A.NetClass != 'Default'", &context));
    }

    /// ★ A condition can read the role. **This is the entrance to the role layer.**
    #[test]
    fn conditions_can_read_the_net_role() {
        let context = EvalContext::single(ItemContext::default().with_role(NetRole::Rf));
        assert!(eval("A.NetRole == 'rf'", &context));
        assert!(eval("A.NetRole != 'ground'", &context));
        // `Role` works too
        assert!(eval("A.Role == 'rf'", &context));
    }

    /// The role is **independent** of the class. Role rules keep working when the class is renamed.
    #[test]
    fn role_and_class_are_independent() {
        let context = EvalContext::single(
            ItemContext::default()
                .with_role(NetRole::PowerSwitchNode)
                .with_net_class("MyOwnClassName"),
        );
        assert!(eval("A.NetRole == 'power_switch_node'", &context));
        assert!(!eval("A.NetClass == 'power_switch_node'", &context));
    }

    /// A condition that looks at a pair of roles. **Rules that classes cannot express can be written here.**
    #[test]
    fn a_pair_of_roles_can_be_named_in_one_condition() {
        let source = "A.NetRole == 'power_switch_node' && B.NetRole == 'analog_sense'";
        let hit = EvalContext::pair(
            ItemContext::default().with_role(NetRole::PowerSwitchNode),
            ItemContext::default().with_role(NetRole::AnalogSense),
        );
        assert!(eval(source, &hit));

        // The reverse order does not match. That is why the generator has to emit the symmetric form (RolePolicy)
        let swapped = EvalContext::pair(
            ItemContext::default().with_role(NetRole::AnalogSense),
            ItemContext::default().with_role(NetRole::PowerSwitchNode),
        );
        assert!(!eval(source, &swapped));
    }

    #[test]
    fn an_unclassified_net_is_not_the_same_as_no_net() {
        let unclassified = EvalContext::single(ItemContext::default().with_role(NetRole::Unknown));
        assert!(eval("A.NetRole == 'unknown'", &unclassified));

        let no_net = EvalContext::single(ItemContext::default());
        assert!(
            !eval("A.NetRole == 'unknown'", &no_net),
            "copper that is on no net is outside the role rules"
        );
    }

    #[test]
    fn missing_property_never_matches() {
        // An object whose net class is not decided
        let context = EvalContext::single(ItemContext::default());
        assert!(!eval("A.NetClass == 'RF_50R'", &context));
        assert!(
            !eval("A.NetClass != 'RF_50R'", &context),
            "with no information, != must not hold either"
        );
    }

    #[test]
    fn missing_b_never_matches() {
        let context = EvalContext::single(ItemContext::default().with_net_class("Default"));
        assert!(!eval("B.NetClass == 'Default'", &context));
        assert!(!eval("B.insideArea('X')", &context));
    }

    /// ★ Whether the antenna rule from DESIGN.md, "Design rules", can be written as it is.
    #[test]
    fn antenna_keepout_rule_from_the_design_document() {
        let source = "A.insideArea('ANTENNA_KEEPOUT') && A.NetClass != 'RF_50R'";

        // An ordinary track inside the antenna area → violation
        let ordinary = EvalContext::single(
            ItemContext::default()
                .with_net_class("Default")
                .inside("ANTENNA_KEEPOUT", true),
        );
        assert!(
            eval(source, &ordinary),
            "a non-RF track inside the area is caught"
        );

        // The RF feed line inside the antenna area → passes as the exception
        let rf = EvalContext::single(
            ItemContext::default()
                .with_net_class("RF_50R")
                .inside("ANTENNA_KEEPOUT", true),
        );
        assert!(!eval(source, &rf), "the RF feed line is let through");

        // An ordinary track outside the area → not concerned
        let outside = EvalContext::single(ItemContext::default().with_net_class("Default"));
        assert!(!eval(source, &outside));
    }

    #[test]
    fn area_predicates_are_distinguished() {
        // An object whose centre is inside the area but which sticks out of it
        let mut item = ItemContext::default();
        item.inside_areas.push("KEEPOUT".into());
        item.intersecting_areas.push("KEEPOUT".into());
        let context = EvalContext::single(item);

        assert!(eval("A.insideArea('KEEPOUT')", &context));
        assert!(eval("A.intersectsArea('KEEPOUT')", &context));
        assert!(
            !eval("A.enclosedByArea('KEEPOUT')", &context),
            "not completely contained"
        );
    }

    #[test]
    fn logical_operators_and_precedence() {
        let context = EvalContext::single(
            ItemContext::default()
                .with_net_class("Power")
                .with_kind(ItemKind::Track),
        );
        assert!(eval("A.NetClass == 'Power' && A.Type == 'track'", &context));
        assert!(eval("A.NetClass == 'Power' || A.Type == 'via'", &context));
        assert!(!eval("A.NetClass == 'Power' && A.Type == 'via'", &context));

        // && binds tighter than ||
        let expr = parse("A.Type == 'via' || A.NetClass == 'Power' && A.Type == 'track'").unwrap();
        assert!(expr.eval(&context));
        assert!(matches!(expr, Expr::Or(..)), "the top is ||: {expr:?}");
    }

    #[test]
    fn negation_works_and_does_not_swallow_ne() {
        let context = EvalContext::single(ItemContext::default().with_net_class("Default"));
        assert!(eval("!(A.NetClass == 'RF_50R')", &context));
        assert!(
            eval("A.NetClass != 'RF_50R'", &context),
            "!= is a different thing"
        );
        // It belongs to no area, so insideArea is false and its negation is true
        assert!(eval("!A.insideArea('X')", &context));
    }

    #[test]
    fn parentheses_override_precedence() {
        let context = EvalContext::single(
            ItemContext::default()
                .with_net_class("Power")
                .with_kind(ItemKind::Via),
        );
        // (A || B) && C
        assert!(eval(
            "(A.Type == 'track' || A.Type == 'via') && A.NetClass == 'Power'",
            &context
        ));
    }

    #[test]
    fn pair_conditions_reference_both_objects() {
        let context = EvalContext::pair(
            ItemContext::default().with_net_class("RF_50R"),
            ItemContext::default().with_net_class("Default"),
        );
        assert!(eval(
            "A.NetClass == 'RF_50R' && B.NetClass == 'Default'",
            &context
        ));
        assert!(eval("A.NetClass != B.NetClass", &context));
        assert!(!eval("A.NetClass == B.NetClass", &context));
    }

    #[test]
    fn member_of_matches_a_component() {
        let item = ItemContext {
            component: Some("U1".into()),
            ..ItemContext::default()
        };
        let context = EvalContext::single(item);
        assert!(eval("A.memberOf('U1')", &context));
        assert!(!eval("A.memberOf('U2')", &context));
    }

    #[test]
    fn double_quotes_are_accepted_too() {
        let context = EvalContext::single(ItemContext::default().with_net_class("RF_50R"));
        assert!(eval(r#"A.NetClass == "RF_50R""#, &context));
    }

    #[test]
    fn referenced_areas_are_collected_for_preprocessing() {
        let expr = parse(
            "A.insideArea('ANTENNA_KEEPOUT') || B.enclosedByArea('SHIELD') || A.memberOf('U1')",
        )
        .unwrap();
        assert_eq!(expr.referenced_areas(), ["ANTENNA_KEEPOUT", "SHIELD"]);
    }

    #[test]
    fn display_round_trips_through_parse() {
        for source in [
            "A.NetClass == 'RF_50R'",
            "A.insideArea('ANTENNA_KEEPOUT') && A.NetClass != 'RF_50R'",
            "!(A.Type == 'via')",
            "A.NetClass == B.NetClass",
            "(A.Type == 'track' || A.Type == 'via') && A.Layer == 'L1'",
            "A.NetRole == 'power_switch_node' && B.NetRole == 'analog_sense'",
            "A.insideArea('ANTENNA_KEEPOUT') && A.NetRole != 'rf'",
        ] {
            let expr = parse(source).unwrap_or_else(|e| panic!("{source}: {e}"));
            let printed = expr.to_string();
            let reparsed = parse(&printed).unwrap_or_else(|e| panic!("{printed}: {e}"));
            assert_eq!(reparsed, expr, "{source} → {printed}");
        }
    }

    #[test]
    fn malformed_input_is_rejected_with_a_position() {
        assert!(matches!(
            parse("A.NetClass"),
            Err(ExprError::Expected { .. })
        ));
        assert!(matches!(
            parse("A.Bogus == 'x'"),
            Err(ExprError::UnknownProperty { .. })
        ));
        assert!(matches!(
            parse("A.notAFunction('x')"),
            Err(ExprError::UnknownFunction { .. })
        ));
        assert!(matches!(
            parse("C.NetClass == 'x'"),
            Err(ExprError::UnexpectedChar { .. })
        ));
        assert!(matches!(
            parse("A.NetClass == 'x' garbage"),
            Err(ExprError::TrailingInput { .. })
        ));
        assert!(matches!(
            parse("(A.NetClass == 'x'"),
            Err(ExprError::Expected { .. })
        ));
        assert!(matches!(
            parse("A.NetClass == 'unterminated"),
            Err(ExprError::UnexpectedEnd)
        ));
    }

    #[test]
    fn numbers_compare_numerically() {
        let expr = parse("A.NetClass == 'x'").unwrap();
        // Exercise the number-to-number comparison path directly
        let numeric = Expr::Compare {
            left: Value::Number(2.0),
            op: CompareOp::Lt,
            right: Value::Number(10.0),
        };
        assert!(numeric.eval(&EvalContext::default()));
        // A string comparison would give "10" < "2", so this shows the numeric path is in effect
        let as_text = Expr::Compare {
            left: Value::Text("2".into()),
            op: CompareOp::Lt,
            right: Value::Text("10".into()),
        };
        assert!(!as_text.eval(&EvalContext::default()));
        let _ = expr;
    }
}
