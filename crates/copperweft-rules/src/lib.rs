//! The design rule model and the condition language (DESIGN.md, "Design rules").

mod constraint;
mod expr;
mod fab;
mod netclass;
mod policy;
mod ruleset;

pub use constraint::{Bounds, BoundsViolation, Constraint, ItemKind, LayerScope, Severity};
pub use expr::{
    CompareOp, EvalContext, Expr, ExprError, ItemContext, Predicate, Property, Subject, Value,
    parse as parse_condition,
};
pub use fab::{FabProfile, JlcDensity};
pub use netclass::{DEFAULT_CLASS, NetClass, NetClassError, NetClasses, ResolvedNetClass};
pub use policy::{AreaReservation, RolePolicy, RoleProfile, RoleScope, RoleSeparation};
pub use ruleset::LcscPart;
pub use ruleset::PinExpectation;
pub use ruleset::PinTable;
pub use ruleset::StockQuote;
pub use ruleset::Volume;
pub use ruleset::{
    Load, NetTie, Resolved, Rule, RuleSet, SignalGroup, StoredRule, StoredRules, TiePlace,
};
