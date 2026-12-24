//! German for `copperweft-io-kicad` and `copperweft-place`.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    (
        "Opening the imported project…",
        "Importiertes Projekt wird geöffnet…",
    ),
    (
        "Courtyards converted to bounding boxes",
        "Bestückungsgrenzen in umschließende Rechtecke umgewandelt",
    ),
    ("KiCad compatibility check", "KiCad-Kompatibilitätsprüfung"),
    (
        "Resolve errors before importing.",
        "Vor dem Import Fehler beheben.",
    ),
    (
        "I accept the listed omissions.",
        "Ich akzeptiere die aufgeführten Auslassungen.",
    ),
    ("Copy report", "Bericht kopieren"),
    ("Import KiCad project", "KiCad-Projekt importieren"),
    (
        "Import report saved in kicad-import.json",
        "Bericht in kicad-import.json gespeichert",
    ),
    (
        "Project rules (estimate) {errors} · Copperweft DRC {total} · Unrouted {open}",
        "Projektregeln (Schätzung) {errors} · Copperweft DRC {total} · Unverlegt {open}",
    ),
    (
        "Project estimate unavailable",
        "Projektschätzung nicht verfügbar",
    ),
    (
        "Components {parts} · Nets {nets} · Tracks {tracks} · Vias {vias}",
        "Bauteile {parts} · Netze {nets} · Leiterbahnen {tracks} · Vias {vias}",
    ),
    ("Blocking errors", "Blockierende Fehler"),
    ("Omitted data", "Ausgelassene Daten"),
    ("Conversions and defaults", "Umwandlungen und Vorgaben"),
    ("Copperweft DRC", "Copperweft-DRC"),
    (
        "Copperweft DRC errors {errors} · Unrouted {open}. KiCad DRC was not run.",
        "Copperweft-DRC-Fehler {errors} · Unverbunden {open}. KiCad-DRC nicht ausgeführt.",
    ),
    ("Custom design rules omitted", "Eigene Regeln entfallen"),
    (
        "Unspecified finish uses HASL",
        "HASL als Standardoberfläche",
    ),
    ("Dielectric plies combined", "Dielektrika zusammengefasst"),
    ("Default dielectric permittivity", "Standard-Permittivität"),
    ("Standard stackup used", "Standardlagenaufbau"),
    ("Arcs converted to polylines", "Bögen als Linienzüge"),
    (
        "Curved edges converted to polylines",
        "Rundungen als Linienzüge",
    ),
    ("Copper text omitted", "Kupfertext entfällt"),
    (
        "Drawings or groups omitted",
        "Zeichnungen oder Gruppen entfallen",
    ),
    ("Generated teardrops omitted", "Teardrops entfallen"),
    (
        "Sheet placement rules omitted",
        "Blattplatzierungsregeln entfallen",
    ),
    ("Zones split by layer", "Zonen nach Lage aufgeteilt"),
    ("BOM exclusions omitted", "Stücklistenausschlüsse entfallen"),
    (
        "Placement exclusions omitted",
        "Bestückungsausschlüsse entfallen",
    ),
    (
        "Custom footprint properties omitted",
        "Weitere Footprint-Attribute entfallen",
    ),
    (
        "Schematic omitted in board-only mode",
        "Schaltplan beim Platinenimport ausgelassen",
    ),
    ("Hierarchical sheets omitted", "Hierarchieblätter entfallen"),
    (
        "Hierarchical sheets flattened into one sheet. Child drawings and wiring omitted",
        "Die Blätter werden zusammengeführt. Zeichnungen und Leitungsverläufe der Unterblätter entfallen.",
    ),
    (
        "Power or schematic-only symbols omitted",
        "Versorgungs- und reine Schaltplansymbole entfallen",
    ),
    (
        "Sheet labels, marks or drawings omitted",
        "Beschriftungen und Zeichnungen entfallen",
    ),
    (
        "Wire paths omitted. Connectivity comes from the PCB",
        "Leitungsverlauf entfällt. Verbindungen aus Platine",
    ),
    (
        "Multiple units grouped by reference",
        "Einheiten nach Referenz gruppiert",
    ),
    ("Copperweft rule defaults used", "Copperweft-Standardregeln"),
    ("Board rules omitted", "Platinenregeln entfallen"),
    ("Net class fields omitted", "Netzklassenfelder entfallen"),
    (
        "Project rules omitted in PCB-only mode",
        "Projektregeln beim PCB-Import ausgelassen",
    ),
    ("Unrouted connections", "Ungeroutete Verbindungen"),
    (
        "Select .kicad_sch to link a schematic to its matching PCB. Connections come from the PCB. Sheet placement rules are omitted. Project files import class dimensions, exact assignments and selected minima. Other rules and missing stackup values use defaults. Verify layer thicknesses and finish. Drawings, copper text, teardrops, sourcing and BOM/placement exclusions are omitted. Cached fills use KiCad rules. Check clearances and connectivity before fabrication.",
        "Mit .kicad_sch wird ein Schaltplan mit der passenden Platine verknüpft. Verbindungen stammen von der Platine. Blattbezogene Platzierungsregeln entfallen. Projektdateien liefern Netzklassenmaße, exakte Zuordnungen und einige Mindestwerte. Sonstige Regeln und fehlende Lagenangaben verwenden Standardwerte. Schichtdicken und Oberfläche prüfen. Zeichnungen, Kupfertext, Teardrops, Beschaffungsdaten und Ausschlüsse aus Stückliste und Bestückung entfallen. Gespeicherte Füllungen folgen KiCad-Regeln. Vor Fertigung Abstände und Verbindungen prüfen.",
    ),
    (
        "Import a KiCad board into a new project. Save changes first.",
        "KiCad-Platine in ein neues Projekt importieren. Änderungen zuerst speichern.",
    ),
    (
        "Cannot represent the slot drill {width}×{height} of pad {pad}",
        "Das Langloch {width}×{height} von Pad {pad} kann nicht dargestellt werden",
    ),
    (
        "The custom shape of pad {pad} is split into {pieces} islands",
        "Die benutzerdefinierte Form von Pad {pad} zerfällt in {pieces} Inseln",
    ),
    (
        "Cannot represent the zone connection setting {setting} of pad {pad}",
        "Die Einstellung {setting} für die Zonenanbindung von Pad {pad} kann nicht dargestellt werden",
    ),
    (
        "Cannot represent the attribute {attribute} of pad {pad}",
        "Das Attribut {attribute} von Pad {pad} kann nicht dargestellt werden",
    ),
];
