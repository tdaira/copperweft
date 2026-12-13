//! Electrical rule check (ERC). DESIGN.md, "Checks".
//!
//! # Why it is needed
//!
//! The claim behind this architecture is that "**the correctness of a circuit
//! can be verified deterministically, so an AI can be made to run a
//! generate → verify → repair loop and converge without a person stepping
//! in**" (DESIGN.md, "Who does what"). Without a verifier the loop cannot
//! run. ERC is its first stage.
//!
//! # What the judgement is based on
//!
//! Two things are looked at together. **There are things neither can say on
//! its own.**
//!
//! | Basis | Who holds it | What it can say |
//! |------|-----------|-------------|
//! | Electrical type of a pin | [`Symbol`] (from `.kicad_sym`) | Outputs colliding, inputs nobody drives |
//! | Role of a net | [`Net::role`] | A signal output is wired to a supply, GND needs no driver |
//!
//! # What is not known is not reported
//!
//! **A net with even one pin whose symbol cannot be resolved is left
//! undecided.** In a design in progress where only half the components have
//! symbols, reporting "no driver" on every net would bury the real mistakes.
//!
//! This is the same idea as the condition expressions of `copperweft-rules`,
//! which "do not apply when information is missing". **A check that is too
//! strict becomes a check that is ignored.**

use std::collections::BTreeMap;

use copperweft_i18n::tr;
use copperweft_model::{Net, NetRole, Netlist, PinRef, PinRole, Symbol};
use copperweft_rules::Severity;
use serde::{Deserialize, Serialize};

/// The kind of check. **The names are kept stable** — they are followed in CI
/// diffs, and their spelling stays in settings files. The JSON spelling
/// matches [`Check::name`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Check {
    /// Two or more logic outputs are on the same net. **Certainly a mistake.**
    DriverConflict,
    /// Two or more pins that supply power are on the same net.
    ///
    /// # Why this is not an Error
    ///
    /// **Libraries write GND pins as `power_out`** (the exposed pad of a
    /// regulator, the `GND` of a memory). As an Error, **every GND net of
    /// a working board would be an error**.
    ///
    /// On a ground net no judgement is made at all.
    PowerConflict,
    /// A pin that must not be connected (`no_connect`) is wired to other pins.
    NoConnectWired,
    /// The net has only one pin (it is connected to nothing).
    DanglingNet,
    /// A net of inputs only. **Nobody drives it.**
    UndrivenInput,
    /// A net of power-receiving pins only. **Nobody supplies it.**
    NoPowerSource,
    /// The pad the netlist points at is not in the symbol.
    UnknownPin,
}

impl Check {
    pub const ALL: [Check; 7] = [
        Check::DriverConflict,
        Check::PowerConflict,
        Check::NoConnectWired,
        Check::DanglingNet,
        Check::UndrivenInput,
        Check::NoPowerSource,
        Check::UnknownPin,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Check::DriverConflict => "driver_conflict",
            Check::PowerConflict => "power_conflict",
            Check::NoConnectWired => "no_connect_wired",
            Check::DanglingNet => "dangling_net",
            Check::UndrivenInput => "undriven_input",
            Check::NoPowerSource => "no_power_source",
            Check::UnknownPin => "unknown_pin",
        }
    }

    /// The default severity.
    ///
    /// **Only what is certainly a mistake is an Error.** A net with no driver
    /// can be a false positive with a library whose symbol types are loose
    /// (many `unspecified`), so it stays a warning.
    pub const fn default_severity(self) -> Severity {
        match self {
            Check::DriverConflict | Check::NoConnectWired => Severity::Error,
            Check::PowerConflict
            | Check::DanglingNet
            | Check::UndrivenInput
            | Check::NoPowerSource
            | Check::UnknownPin => Severity::Warning,
        }
    }
}

impl core::fmt::Display for Check {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.name())
    }
}

/// One violation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErcViolation {
    pub check: Check,
    pub severity: Severity,
    pub message: String,
    /// Which net this is about.
    pub net: String,
    /// The pins involved. **They point at what to fix.**
    pub pins: Vec<PinRef>,
}

impl core::fmt::Display for ErcViolation {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let pins: Vec<String> = self.pins.iter().map(ToString::to_string).collect();
        write!(f, "[{:?}] {}: {}", self.severity, self.check, self.message)?;
        if !pins.is_empty() {
            write!(f, " ({})", pins.join(" / "))?;
        }
        Ok(())
    }
}

/// The result of a check.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ErcReport {
    pub violations: Vec<ErcViolation>,
    /// The number of nets that could be judged.
    pub checked_nets: usize,
    /// The number of nets left undecided because their symbols were incomplete.
    ///
    /// **If it is not 0, the check has looked at only part of the board.** That
    /// is not hidden.
    pub skipped_nets: usize,
}

impl ErcReport {
    pub fn is_clean(&self) -> bool {
        self.violations.is_empty()
    }

    pub fn has_errors(&self) -> bool {
        self.errors().next().is_some()
    }

    /// Only the violations of the given severity.
    ///
    /// **This is the single way to take violations out by severity.** With one
    /// accessor per severity, a severity that has none (`Info`, say) piles up
    /// **appearing in neither**.
    pub fn at(&self, severity: Severity) -> impl Iterator<Item = &ErcViolation> {
        self.violations
            .iter()
            .filter(move |v| v.severity == severity)
    }

    pub fn errors(&self) -> impl Iterator<Item = &ErcViolation> {
        self.at(Severity::Error)
    }

    pub fn warnings(&self) -> impl Iterator<Item = &ErcViolation> {
        self.at(Severity::Warning)
    }

    /// Notes. **A check whose severity was lowered ends up here.**
    pub fn notes(&self) -> impl Iterator<Item = &ErcViolation> {
        self.at(Severity::Info)
    }

    /// The count per severity.
    pub fn counts_by_severity(&self) -> BTreeMap<Severity, usize> {
        let mut out = BTreeMap::new();
        for violation in &self.violations {
            *out.entry(violation.severity).or_default() += 1;
        }
        out
    }

    /// The count per kind.
    pub fn counts(&self) -> BTreeMap<Check, usize> {
        let mut out = BTreeMap::new();
        for violation in &self.violations {
            *out.entry(violation.check).or_default() += 1;
        }
        out
    }
}

/// The settings of the check.
///
/// # They can be saved
///
/// "Ignore this check" is **a person's decision**, so it must not vanish on
/// restart. The project format holds it as `checks.json`
/// (`copperweft_project`).
///
/// # A check missing from the map gets its default severity
///
/// `severities` may be written only in part. This is so that **an old
/// settings file does not break when checks are added**.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ErcOptions {
    /// The severity per kind. [`Severity::Ignore`] means it is not reported.
    #[serde(default)]
    pub severities: BTreeMap<Check, Severity>,
}

impl Default for ErcOptions {
    fn default() -> Self {
        Self {
            severities: Check::ALL
                .into_iter()
                .map(|check| (check, check.default_severity()))
                .collect(),
        }
    }
}

impl ErcOptions {
    fn severity(&self, check: Check) -> Severity {
        self.severities
            .get(&check)
            .copied()
            .unwrap_or_else(|| check.default_severity())
    }

    /// Changes the severity of one check.
    pub fn with(mut self, check: Check, severity: Severity) -> Self {
        self.severities.insert(check, severity);
        self
    }
}

/// Checks a netlist.
///
/// `symbol_of` looks up the symbol from a reference designator (`U1`).
/// **Building that mapping is the caller's job** — resolving a symbol from a
/// part number belongs to part management.
///
/// `options` gives the severity of each check ([`ErcOptions::default`] for the standard ones).
pub fn check<'a>(
    netlist: &Netlist,
    symbol_of: impl Fn(&str) -> Option<&'a Symbol>,
    options: &ErcOptions,
) -> ErcReport {
    let mut report = ErcReport::default();

    for net in netlist.nets() {
        // A pin that does not appear in the ratsnest is taken to have been
        // connected in copper by a person. It is connected electrically, so it
        // counts here.
        let pins: Vec<&copperweft_model::NetPin> = net.pins.iter().collect();

        // A net with only one pin can be told without a symbol.
        if pins.len() < 2 {
            push(
                &mut report,
                options,
                Check::DanglingNet,
                net,
                tr!(
                    "Net {net} has only {count} pin(s)",
                    net = net.name,
                    count = pins.len()
                ),
                pins.iter().map(|pin| pin.pin.clone()).collect(),
            );
        }

        // Collect the pin types. If even one cannot be looked up, this net is
        // left undecided.
        let mut roles: Vec<(PinRef, PinRole)> = Vec::new();
        let mut resolved = true;
        for pin in &pins {
            let Some(symbol) = symbol_of(&pin.pin.reference) else {
                resolved = false;
                continue;
            };
            match symbol.pin(&pin.pin.pad) {
                Some(found) => roles.push((pin.pin.clone(), found.role)),
                None => {
                    // The symbol was found but it has no such pad. **This can be said.**
                    push(
                        &mut report,
                        options,
                        Check::UnknownPin,
                        net,
                        tr!(
                            "{pin} is a pad that symbol {symbol} does not have",
                            pin = pin.pin,
                            symbol = symbol.name
                        ),
                        vec![pin.pin.clone()],
                    );
                    resolved = false;
                }
            }
        }
        if !resolved {
            report.skipped_nets += 1;
            continue;
        }
        report.checked_nets += 1;

        check_roles(&mut report, options, net, &roles);
    }

    // Keep the report order stable. **Following diffs in CI needs it.**
    report.violations.sort_by(|a, b| {
        a.check
            .cmp(&b.check)
            .then(a.net.cmp(&b.net))
            .then(a.message.cmp(&b.message))
    });
    report
}

/// The judgement for a net whose types are all known.
fn check_roles(
    report: &mut ErcReport,
    options: &ErcOptions,
    net: &Net,
    roles: &[(PinRef, PinRole)],
) {
    // Two or more driving pins are on the same net.
    //
    // **No judgement is made on ground.** Libraries write GND pins as
    // `power_out` (the exposed pad of a regulator, the GND of a memory), so
    // looking at every net alike would catch every GND net of a working board.
    if net.role != NetRole::Ground {
        let drivers: Vec<PinRef> = roles
            .iter()
            .filter(|(_, role)| role.drives())
            .map(|(pin, _)| pin.clone())
            .collect();
        if drivers.len() >= 2 {
            // With a logic output involved it is certainly a mistake. Between
            // supplies it can be just a loosely written library, so it stays a
            // warning.
            let has_logic_output = roles.iter().any(|(_, role)| *role == PinRole::Output);
            let (check, message) = if has_logic_output {
                (
                    Check::DriverConflict,
                    tr!(
                        "Net {net} has {count} driving pins",
                        net = net.name,
                        count = drivers.len()
                    ),
                )
            } else {
                (
                    Check::PowerConflict,
                    tr!(
                        "Net {net} has {count} pins that supply power",
                        net = net.name,
                        count = drivers.len()
                    ),
                )
            };
            push(report, options, check, net, message, drivers);
        }
    }

    // A pin that must not be connected is wired. **Certainly a mistake.**
    if roles.len() >= 2 {
        let wired: Vec<PinRef> = roles
            .iter()
            .filter(|(_, role)| *role == PinRole::NoConnect)
            .map(|(pin, _)| pin.clone())
            .collect();
        if !wired.is_empty() {
            push(
                report,
                options,
                Check::NoConnectWired,
                net,
                tr!(
                    "A pin that must not be connected is on net {net}",
                    net = net.name
                ),
                wired,
            );
        }
    }

    if roles.len() < 2 {
        return; // DanglingNet has already said it for a net of one pin
    }

    // Power-receiving pins only. Nobody supplies it.
    if roles.iter().all(|(_, role)| *role == PinRole::PowerIn) {
        // **GND and supply rails come from the edge of the board (a
        // connector, a battery).** Those pins are plain pins in the symbol,
        // so unless they are excluded by role every supply net becomes a
        // warning.
        if !matches!(net.role, NetRole::Ground | NetRole::Power) {
            push(
                report,
                options,
                Check::NoPowerSource,
                net,
                tr!(
                    "Net {net} has only power-receiving pins and no source",
                    net = net.name
                ),
                roles.iter().map(|(pin, _)| pin.clone()).collect(),
            );
        }
    // Inputs only. Nobody drives it.
    // Ground comes from the edge of the board, so it is excluded.
    } else if net.role != NetRole::Ground
        && roles
            .iter()
            .all(|(_, role)| matches!(role, PinRole::Input | PinRole::PowerIn))
    {
        push(
            report,
            options,
            Check::UndrivenInput,
            net,
            tr!(
                "Net {net} has only inputs and no pin that drives it",
                net = net.name
            ),
            roles.iter().map(|(pin, _)| pin.clone()).collect(),
        );
    }
}

fn push(
    report: &mut ErcReport,
    options: &ErcOptions,
    check: Check,
    net: &Net,
    message: String,
    pins: Vec<PinRef>,
) {
    let severity = options.severity(check);
    // **Use the same test as DRC** (`DrcReport::push`). Looking at `Ignore`
    // alone would make this side the one that misses out when a severity is
    // added.
    if !severity.is_reported() {
        return;
    }
    report.violations.push(ErcViolation {
        check,
        severity,
        message,
        net: net.name.clone(),
        pins,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use copperweft_model::{NetPin, SymbolPin};

    fn symbol(name: &str, pins: &[(&str, &str, PinRole)]) -> Symbol {
        Symbol::new(name).with_pins(
            pins.iter()
                .map(|(number, pin_name, role)| SymbolPin::new(*number, *pin_name, *role)),
        )
    }

    fn net(name: &str, role: NetRole, pins: &[(&str, &str)]) -> Net {
        Net::new(name)
            .with_role(role)
            .with_pins(pins.iter().map(|(r, p)| NetPin::new(PinRef::new(*r, *p))))
    }

    /// A component with one output and one input, and a component that receives power.
    fn parts() -> BTreeMap<String, Symbol> {
        BTreeMap::from([
            (
                "U1".to_owned(),
                symbol(
                    "DRIVER",
                    &[
                        ("1", "OUT", PinRole::Output),
                        ("2", "IN", PinRole::Input),
                        ("3", "VDD", PinRole::PowerIn),
                        ("4", "NC", PinRole::NoConnect),
                    ],
                ),
            ),
            (
                "U2".to_owned(),
                symbol(
                    "SINK",
                    &[
                        ("1", "IN", PinRole::Input),
                        ("2", "OUT", PinRole::Output),
                        ("3", "VDD", PinRole::PowerIn),
                    ],
                ),
            ),
            (
                "REG".to_owned(),
                symbol("REGULATOR", &[("1", "VOUT", PinRole::PowerOut)]),
            ),
        ])
    }

    fn run(netlist: &Netlist) -> ErcReport {
        let parts = parts();
        check(
            netlist,
            |reference| parts.get(reference),
            &ErcOptions::default(),
        )
    }

    #[test]
    fn a_healthy_net_reports_nothing() {
        let mut netlist = Netlist::new();
        netlist.add(net("SIG", NetRole::Digital, &[("U1", "1"), ("U2", "1")]));
        let report = run(&netlist);
        assert!(report.is_clean(), "{:?}", report.violations);
        assert_eq!(report.checked_nets, 1);
        assert_eq!(report.skipped_nets, 0);
    }

    /// ★ Outputs collide. **A mistake that cannot be told without the types.**
    #[test]
    fn two_drivers_on_one_net_is_an_error() {
        let mut netlist = Netlist::new();
        netlist.add(net("SIG", NetRole::Digital, &[("U1", "1"), ("U2", "2")]));
        let report = run(&netlist);
        assert!(report.has_errors());
        let violation = &report.violations[0];
        assert_eq!(violation.check, Check::DriverConflict);
        assert_eq!(violation.pins.len(), 2);
        assert!(violation.to_string().contains("U1.1"), "{violation}");
    }

    /// ★ A regulator output colliding with a logic output is a certain mistake.
    #[test]
    fn a_power_output_conflicts_with_a_logic_output() {
        let mut netlist = Netlist::new();
        netlist.add(net("VOUT", NetRole::Power, &[("REG", "1"), ("U2", "2")]));
        assert_eq!(run(&netlist).violations[0].check, Check::DriverConflict);
    }

    /// ★ A library writing GND pins as `power_out` is not made a mistake.
    ///
    /// Symbol libraries do write it that way (the exposed pad of a regulator,
    /// the GND of a memory). Calling that a mistake would make every
    /// GND net of a working board an error.
    #[test]
    fn ground_pins_declared_as_power_outputs_are_not_a_conflict() {
        let grounds = BTreeMap::from([
            (
                "U1".to_owned(),
                symbol("PMIC", &[("25", "AVSS", PinRole::PowerOut)]),
            ),
            (
                "U2".to_owned(),
                symbol("FLASH", &[("4", "GND", PinRole::PowerOut)]),
            ),
        ]);
        let mut netlist = Netlist::new();
        netlist.add(net("GND", NetRole::Ground, &[("U1", "25"), ("U2", "4")]));

        let report = check(
            &netlist,
            |reference| grounds.get(reference),
            &ErcOptions::default(),
        );
        assert!(report.is_clean(), "{:?}", report.violations);
    }

    /// Supplies colliding is reported as a warning anywhere but on ground.
    #[test]
    fn two_power_outputs_on_a_signal_net_are_a_warning_not_an_error() {
        let sources = BTreeMap::from([
            (
                "REG1".to_owned(),
                symbol("REG", &[("1", "VOUT", PinRole::PowerOut)]),
            ),
            (
                "REG2".to_owned(),
                symbol("REG", &[("1", "VOUT", PinRole::PowerOut)]),
            ),
        ]);
        let mut netlist = Netlist::new();
        netlist.add(net(
            "VRAIL",
            NetRole::Power,
            &[("REG1", "1"), ("REG2", "1")],
        ));

        let report = check(
            &netlist,
            |reference| sources.get(reference),
            &ErcOptions::default(),
        );
        assert!(!report.has_errors(), "must not be an Error");
        assert_eq!(report.violations[0].check, Check::PowerConflict);
        assert_eq!(report.violations[0].severity, Severity::Warning);
    }

    /// Wiring open-drain outputs in parallel is the right way to use them. **Not a conflict.**
    #[test]
    fn open_collector_outputs_may_be_wired_together() {
        let parts = BTreeMap::from([
            (
                "U1".to_owned(),
                symbol("OC", &[("1", "INT", PinRole::OpenCollector)]),
            ),
            (
                "U2".to_owned(),
                symbol("OC", &[("1", "INT", PinRole::OpenCollector)]),
            ),
        ]);
        let mut netlist = Netlist::new();
        netlist.add(net("IRQ", NetRole::Digital, &[("U1", "1"), ("U2", "1")]));
        assert!(check(&netlist, |r| parts.get(r), &ErcOptions::default()).is_clean());
    }

    /// ★ A pin that must not be connected is wired.
    #[test]
    fn a_no_connect_pin_that_is_wired_is_an_error() {
        let mut netlist = Netlist::new();
        netlist.add(net("SIG", NetRole::Digital, &[("U1", "4"), ("U2", "1")]));
        let report = run(&netlist);
        assert!(report.has_errors());
        assert_eq!(report.violations[0].check, Check::NoConnectWired);
    }

    /// A `no_connect` on its own is not a mistake. **Unconnected is how it should be.**
    #[test]
    fn a_no_connect_pin_on_its_own_is_fine_apart_from_being_dangling() {
        let mut netlist = Netlist::new();
        netlist.add(net("NC", NetRole::Unknown, &[("U1", "4")]));
        let report = run(&netlist);
        assert_eq!(report.counts().get(&Check::NoConnectWired), None);
        assert_eq!(report.counts().get(&Check::DanglingNet), Some(&1));
    }

    #[test]
    fn a_net_with_one_pin_is_reported() {
        let mut netlist = Netlist::new();
        netlist.add(net("LONELY", NetRole::Digital, &[("U1", "1")]));
        let report = run(&netlist);
        assert_eq!(report.violations[0].check, Check::DanglingNet);
        assert_eq!(report.violations[0].severity, Severity::Warning);
    }

    /// ★ A net of inputs only. Nobody drives it.
    #[test]
    fn a_net_of_only_inputs_has_no_driver() {
        let mut netlist = Netlist::new();
        netlist.add(net(
            "FLOATING",
            NetRole::Digital,
            &[("U1", "2"), ("U2", "1")],
        ));
        let report = run(&netlist);
        assert_eq!(report.violations[0].check, Check::UndrivenInput);
    }

    /// ★ A net of power-receiving pins only. Nobody supplies it.
    #[test]
    fn a_supply_net_without_a_source_is_reported() {
        let mut netlist = Netlist::new();
        netlist.add(net(
            "VDD_ISLAND",
            NetRole::Digital, // with the power role it comes from the edge and is excluded
            &[("U1", "3"), ("U2", "3")],
        ));
        let report = run(&netlist);
        assert_eq!(report.violations[0].check, Check::NoPowerSource);
    }

    /// ★ Power and ground come from the edge of the board. **Unless excluded, everything is a warning.**
    #[test]
    fn ground_and_power_rails_do_not_need_a_driver_in_the_netlist() {
        let mut netlist = Netlist::new();
        netlist.add(net("VDD", NetRole::Power, &[("U1", "3"), ("U2", "3")]));
        netlist.add(net("GND", NetRole::Ground, &[("U1", "2"), ("U2", "1")]));
        let report = run(&netlist);
        assert!(report.is_clean(), "{:?}", report.violations);
    }

    /// ★ A net whose symbol cannot be looked up is left undecided.
    ///
    /// **Reporting instead would bury the real mistakes in a design in progress.**
    #[test]
    fn a_net_with_an_unresolved_symbol_is_skipped_not_guessed() {
        let mut netlist = Netlist::new();
        netlist.add(net(
            "SIG",
            NetRole::Digital,
            &[("U1", "2"), ("R9", "1")], // R9 has no symbol
        ));
        let report = run(&netlist);
        assert!(report.is_clean(), "{:?}", report.violations);
        assert_eq!(report.skipped_nets, 1);
        assert_eq!(report.checked_nets, 0, "must not count as judged");
    }

    /// ★ The symbol was found but it has no such pad. **This can be said.**
    #[test]
    fn a_pad_the_symbol_does_not_have_is_reported() {
        let mut netlist = Netlist::new();
        netlist.add(net("SIG", NetRole::Digital, &[("U1", "99"), ("U2", "1")]));
        let report = run(&netlist);
        let violation = report
            .violations
            .iter()
            .find(|v| v.check == Check::UnknownPin)
            .expect("it is reported");
        assert!(violation.message.contains("U1.99"), "{violation}");
        assert_eq!(report.skipped_nets, 1, "the rest is left undecided");
    }

    #[test]
    fn a_check_can_be_turned_off() {
        let mut netlist = Netlist::new();
        netlist.add(net("LONELY", NetRole::Digital, &[("U1", "1")]));
        let parts = parts();
        let options = ErcOptions::default().with(Check::DanglingNet, Severity::Ignore);
        let report = check(&netlist, |r| parts.get(r), &options);
        assert!(report.is_clean());
    }

    #[test]
    fn the_severity_of_a_check_can_be_raised() {
        let mut netlist = Netlist::new();
        netlist.add(net("LONELY", NetRole::Digital, &[("U1", "1")]));
        let parts = parts();
        let options = ErcOptions::default().with(Check::DanglingNet, Severity::Error);
        let report = check(&netlist, |r| parts.get(r), &options);
        assert!(report.has_errors());
    }

    /// The report order is stable. **Following diffs in CI needs it.**
    #[test]
    fn violations_are_reported_in_a_stable_order() {
        let mut netlist = Netlist::new();
        for name in ["Z", "A", "M"] {
            netlist.add(net(name, NetRole::Digital, &[("U1", "1")]));
        }
        let report = run(&netlist);
        let names: Vec<&str> = report.violations.iter().map(|v| v.net.as_str()).collect();
        assert_eq!(names, ["A", "M", "Z"]);
    }

    #[test]
    fn check_names_are_stable() {
        assert_eq!(Check::DriverConflict.name(), "driver_conflict");
        assert_eq!(Check::NoPowerSource.name(), "no_power_source");
        for check in Check::ALL {
            assert!(!check.name().is_empty());
        }
    }

    #[test]
    fn only_certain_errors_block() {
        assert_eq!(Check::DriverConflict.default_severity(), Severity::Error);
        assert_eq!(
            Check::UndrivenInput.default_severity(),
            Severity::Warning,
            "stays a warning because a library with loose types can cause false positives"
        );
    }

    // ── Handling of the settings ──────────────────────────────

    /// ★ A check whose severity was lowered must not end up unreachable from every accessor.
    #[test]
    fn a_check_lowered_to_info_is_still_reachable() {
        let mut netlist = Netlist::new();
        netlist.add(net("LONELY", NetRole::Digital, &[("U1", "1")]));
        let parts = parts();
        let options = ErcOptions::default().with(Check::DanglingNet, Severity::Info);
        let report = check(&netlist, |r| parts.get(r), &options);

        assert_eq!(report.violations.len(), 1);
        assert_eq!(report.notes().count(), 1, "Info cannot be taken out");
        assert_eq!(report.errors().count(), 0);
        assert_eq!(report.warnings().count(), 0);
        assert!(!report.has_errors());
        assert_eq!(report.counts_by_severity().get(&Severity::Info), Some(&1));
    }

    /// `Ignore` is not even recorded. **It does not show in the counts either.**
    #[test]
    fn an_ignored_check_leaves_no_trace() {
        let mut netlist = Netlist::new();
        netlist.add(net("LONELY", NetRole::Digital, &[("U1", "1")]));
        let parts = parts();
        let options = ErcOptions::default().with(Check::DanglingNet, Severity::Ignore);
        let report = check(&netlist, |r| parts.get(r), &options);
        assert!(report.violations.is_empty());
        assert!(report.counts().is_empty());
        assert!(report.counts_by_severity().is_empty());
    }

    /// ★ Changing a severity does not change whether a net "can be judged".
    ///
    /// Even with `unknown_pin` silenced, the type judgement of that net stays
    /// given up. **Silencing it must not make it count as "known".**
    #[test]
    fn silencing_a_check_does_not_make_the_net_judgeable() {
        let mut netlist = Netlist::new();
        netlist.add(net("SIG", NetRole::Digital, &[("U1", "99"), ("U2", "1")]));
        let parts = parts();
        let options = ErcOptions::default().with(Check::UnknownPin, Severity::Ignore);
        let report = check(&netlist, |r| parts.get(r), &options);

        assert!(report.violations.is_empty(), "it is silent");
        assert_eq!(report.skipped_nets, 1, "but still undecided");
        assert_eq!(report.checked_nets, 0);
    }

    /// ★ The settings can be saved and read back. **A person's decision must not vanish on restart.**
    #[test]
    fn the_options_round_trip_through_json() {
        let options = ErcOptions::default()
            .with(Check::DanglingNet, Severity::Ignore)
            .with(Check::UndrivenInput, Severity::Error);
        let json = serde_json::to_string(&options).expect("serialize");
        let back: ErcOptions = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, options);
        // the spelling matches the name of the check
        assert!(json.contains("dangling_net"), "{json}");
    }

    #[test]
    fn the_json_spelling_matches_the_check_name() {
        for check in Check::ALL {
            let json = serde_json::to_string(&check).expect("serialize");
            assert_eq!(json, format!("\"{}\"", check.name()));
            let back: Check = serde_json::from_str(&json).expect("deserialize");
            assert_eq!(back, check);
        }
    }

    /// ★ Settings written only in part still work. **Adding checks does not break them.**
    #[test]
    fn a_partial_settings_map_falls_back_to_the_defaults() {
        let json = r#"{"severities":{"dangling_net":"ignore"}}"#;
        let options: ErcOptions = serde_json::from_str(json).expect("deserialize");
        assert_eq!(options.severities.len(), 1);

        let mut netlist = Netlist::new();
        netlist.add(net("LONELY", NetRole::Digital, &[("U1", "1")]));
        netlist.add(net("SHORT", NetRole::Digital, &[("U1", "1"), ("U2", "2")]));
        let parts = parts();
        let report = check(&netlist, |r| parts.get(r), &options);

        assert!(
            !report.counts().contains_key(&Check::DanglingNet),
            "it is ignored"
        );
        assert!(report.has_errors(), "a check not written keeps its default");
    }

    #[test]
    fn an_empty_settings_object_behaves_like_the_defaults() {
        let options: ErcOptions = serde_json::from_str("{}").expect("deserialize");
        let mut netlist = Netlist::new();
        netlist.add(net("SHORT", NetRole::Digital, &[("U1", "1"), ("U2", "2")]));
        let parts = parts();
        let with_empty = check(&netlist, |r| parts.get(r), &options);
        let with_default = check(&netlist, |r| parts.get(r), &ErcOptions::default());
        assert_eq!(with_empty, with_default);
    }

    #[test]
    fn an_empty_netlist_is_clean() {
        let report = run(&Netlist::new());
        assert!(report.is_clean());
        assert_eq!(report.checked_nets, 0);
    }
}
