//! Provenance and connectivity ownership — the mechanism that makes "a person's edit always outranks generated work" hold.
//!
//! The core of DESIGN.md, "Provenance and connectivity ownership". The model guarantees
//! that however many times generation (placement, routing, zone fill) is run, nothing a
//! person has touched is broken.
//!
//! # `locked` and `Manual` are different things
//!
//! Confusing the two breaks a hand-drawn antenna (DESIGN.md, "The antenna that is not in the netlist").
//!
//! | Concept | Meaning | What happens if it is violated |
//! |------|------|------------------|
//! | [`Provenance::locked`] | **Do not change or delete what exists** | Tracks a person drew are erased |
//! | [`ConnectivityOwnership::Manual`] | **Do not add new tracks** | A GND track grows onto the antenna feed point and the antenna dies |
//!
//! The feed pin of a hand-drawn inverted-F antenna belongs electrically to the GND net (because the shorting stub
//! connects to the GND plane). With a lock alone, the router sees "an unconnected GND pin" and **adds** a track
//! to the nearest GND. Only marking it `Manual` protects it.

use serde::{Deserialize, Serialize};

/// Who made this object.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Author {
    /// A person created or edited it directly.
    Human,
    /// Auto-placement generated it.
    AutoPlace,
    /// Autorouting generated it.
    AutoRoute,
    /// Zone fill generated it.
    ZoneFill,
    /// An AI agent generated it as part of the circuit design.
    Agent,
    /// Imported from an external file (a KiCad symbol or footprint, a circuit description).
    #[default]
    Import,
}

impl Author {
    /// Whether it carries a person's intent.
    ///
    /// Imported data is also "something somebody made by hand", so it is included in what is protected.
    /// Only the results of generation are discarded on regeneration.
    pub const fn is_human_authored(self) -> bool {
        matches!(self, Author::Human | Author::Import)
    }

    /// Whether it is remade when generation is re-run.
    pub const fn is_regenerable(self) -> bool {
        matches!(
            self,
            Author::AutoPlace | Author::AutoRoute | Author::ZoneFill
        )
    }
}

/// The provenance of an object. Every physical object has one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Provenance {
    pub author: Author,
    /// A person locked it explicitly. It is protected whatever `author` is.
    #[serde(default, skip_serializing_if = "is_false")]
    pub locked: bool,
    /// The design intent. A short explanation such as `"RF matching, keep short"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rationale: Option<String>,
    /// The command that made it (`"board keepout"`, `"antenna"`), when one did.
    ///
    /// **What a command may replace or remove later is what it made, and this
    /// says which that is.** `rationale` is a text a person may rewrite, so it
    /// says nothing about which command made the object.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
}

fn is_false(v: &bool) -> bool {
    !*v
}

impl Provenance {
    /// Marks it as made by a person.
    pub fn human() -> Self {
        Self {
            author: Author::Human,
            ..Self::default()
        }
    }

    /// Marks it as a product of generation.
    pub fn generated(author: Author) -> Self {
        Self {
            author,
            ..Self::default()
        }
    }

    /// Marks it as imported from outside.
    pub fn imported() -> Self {
        Self {
            author: Author::Import,
            ..Self::default()
        }
    }

    pub fn with_rationale(mut self, rationale: impl Into<String>) -> Self {
        self.rationale = Some(rationale.into());
        self
    }

    pub fn locked(mut self) -> Self {
        self.locked = true;
        self
    }

    /// Names the command that made it.
    pub fn made_with(mut self, tool: impl Into<String>) -> Self {
        self.tool = Some(tool.into());
        self
    }

    /// Whether this command made it.
    pub fn is_made_with(&self, tool: &str) -> bool {
        self.tool.as_deref() == Some(tool)
    }

    /// **Whether generation must not delete or regenerate this object.**
    ///
    /// This covers what a person made, what was imported from outside, and what is locked.
    /// Imported objects are included because **what the program cannot make itself, it cannot restore**.
    pub const fn is_protected(&self) -> bool {
        self.locked || self.author.is_human_authored()
    }

    /// **Whether automatic processing must not move this object.**
    ///
    /// The criterion differs from protection against deletion. Auto-placement may move a
    /// component that was merely imported — placing it is auto-placement's job.
    /// What a person placed and what is locked, on the other hand, are not moved.
    ///
    /// Without this distinction, auto-placement could not move a single component
    /// imported from a netlist.
    pub const fn is_modification_protected(&self) -> bool {
        self.locked || matches!(self.author, Author::Human)
    }

    /// Whether this object may be discarded when generation is re-run.
    ///
    /// Only what is not protected and is also a product of generation.
    pub const fn is_regenerable(&self) -> bool {
        !self.is_protected() && self.author.is_regenerable()
    }
}

/// Who is responsible for completing the connection of this net / pad.
///
/// DESIGN.md, "Provenance and connectivity ownership". This is a **separate axis** from
/// `Provenance::locked` (do not change); this one expresses "do not add".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ConnectivityOwnership {
    /// The router owns the connectivity. The default.
    ///
    /// Files once could say `partial` ("a person has done part of it, the router
    /// completes the rest"). Nothing ever set it, and what it asked for is what
    /// this already does — the router keeps a person's copper and adds what is
    /// missing — so **it is read as this**, and an open connection is reported.
    #[default]
    #[serde(alias = "partial")]
    Auto,
    /// **A person has already done it. The router neither adds nor deletes.**
    ///
    /// The unconnected check treats it as satisfied by the locked copper.
    /// Hand-drawn RF structures and antennas are this.
    Manual,
}

impl ConnectivityOwnership {
    /// Whether being unconnected may be reported as a DRC violation.
    ///
    /// `Manual` assumes "a person connected it with copper", so if it is not connected the
    /// finding is of a different kind: not unconnected, but "the manual connection is missing".
    pub const fn report_unconnected_as_error(self) -> bool {
        matches!(self, ConnectivityOwnership::Auto)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn human_and_imported_objects_are_protected() {
        assert!(Provenance::human().is_protected());
        assert!(Provenance::imported().is_protected());
    }

    #[test]
    fn generated_objects_are_regenerable_until_locked() {
        let auto = Provenance::generated(Author::AutoRoute);
        assert!(!auto.is_protected());
        assert!(auto.is_regenerable(), "autorouting results can be rerouted");

        let locked = auto.locked();
        assert!(locked.is_protected(), "locking protects it");
        assert!(
            !locked.is_regenerable(),
            "a locked autorouted track is not subject to rerouting"
        );
    }

    #[test]
    fn human_objects_are_never_regenerable() {
        assert!(!Provenance::human().is_regenerable());
        assert!(!Provenance::imported().is_regenerable());
    }

    #[test]
    fn imported_objects_can_be_moved_but_not_deleted() {
        // Auto-placement may move an imported component, but must not delete it on its own
        let imported = Provenance::imported();
        assert!(imported.is_protected(), "protected from deletion");
        assert!(
            !imported.is_modification_protected(),
            "placement cannot work if auto-placement cannot move it"
        );

        // What a person placed is not moved
        assert!(Provenance::human().is_modification_protected());
        // Once locked, an imported object cannot be moved either
        assert!(Provenance::imported().locked().is_modification_protected());
    }

    #[test]
    fn locking_and_authorship_are_independent_axes() {
        // "Made by a person" and "locked" are separate. Either one protects.
        let human_unlocked = Provenance::human();
        assert!(!human_unlocked.locked);
        assert!(human_unlocked.is_protected());

        let auto_locked = Provenance::generated(Author::ZoneFill).locked();
        assert!(!auto_locked.author.is_human_authored());
        assert!(auto_locked.is_protected());
    }

    #[test]
    fn only_connections_the_router_owns_are_reported_as_unconnected() {
        assert!(
            !ConnectivityOwnership::Manual.report_unconnected_as_error(),
            "no false positive"
        );
        assert!(ConnectivityOwnership::Auto.report_unconnected_as_error());
    }

    #[test]
    fn default_is_the_permissive_automatic_behaviour() {
        assert_eq!(
            ConnectivityOwnership::default(),
            ConnectivityOwnership::Auto
        );
        assert_eq!(Provenance::default().author, Author::Import);
    }

    #[test]
    fn provenance_json_omits_defaults() {
        // Not writing defaults keeps diffs of the text format from filling with noise
        let json = serde_json::to_string(&Provenance::human()).expect("serialize");
        assert_eq!(json, r#"{"author":"human"}"#);
    }

    #[test]
    fn provenance_round_trips_through_json() {
        let original = Provenance::generated(Author::AutoRoute)
            .locked()
            .with_rationale("RF matching, keep short");
        let json = serde_json::to_string(&original).expect("serialize");
        let back: Provenance = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, original);
    }

    #[test]
    fn connectivity_round_trips_through_json() {
        for value in [ConnectivityOwnership::Auto, ConnectivityOwnership::Manual] {
            let json = serde_json::to_string(&value).expect("serialize");
            let back: ConnectivityOwnership = serde_json::from_str(&json).expect("deserialize");
            assert_eq!(back, value);
        }
        assert_eq!(
            serde_json::to_string(&ConnectivityOwnership::Manual).unwrap(),
            r#""manual""#
        );
    }

    /// **A file that says `partial` still opens**, as a connection the router owns:
    /// the router and the unconnected check then agree about it.
    #[test]
    fn a_partial_connection_in_an_old_file_reads_as_automatic() {
        let read: ConnectivityOwnership = serde_json::from_str(r#""partial""#).expect("read");
        assert_eq!(read, ConnectivityOwnership::Auto);
        assert!(read.report_unconnected_as_error());
        assert_eq!(serde_json::to_string(&read).unwrap(), r#""auto""#);
    }

    /// The command that made an object is stored with it; without one it reads as none.
    #[test]
    fn the_tool_is_stored_and_optional() {
        let made = Provenance::generated(Author::Agent)
            .with_rationale("under the battery")
            .made_with("board keepout");
        assert!(made.is_made_with("board keepout"));
        assert!(!made.is_made_with("antenna"));
        let text = serde_json::to_string(&made).expect("stored");
        assert_eq!(
            serde_json::from_str::<Provenance>(&text).expect("read"),
            made
        );
        let bare: Provenance =
            serde_json::from_str(r#"{"author":"agent","rationale":"x"}"#).expect("no tool");
        assert_eq!(bare.tool, None);
    }
}
