//! German for `copperweft-io-kicad` and `copperweft-place`.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    (
        "Select .kicad_sch to link a flat sheet to its matching PCB. Connections come from the PCB. Sheet placement rules are omitted. Project files import class dimensions, exact assignments and selected minima. Other rules and missing stackup values use defaults. Verify layer thicknesses and finish. Drawings, copper text, teardrops, sourcing and BOM/placement exclusions are omitted. Cached fills use KiCad rules. Check clearances and connectivity before fabrication.",
        "Mit .kicad_sch wird ein einzelnes Blatt mit der passenden Platine verknüpft. Verbindungen stammen von der Platine. Blattbezogene Platzierungsregeln entfallen. Projektdateien liefern Netzklassenmaße, exakte Zuordnungen und einige Mindestwerte. Sonstige Regeln und fehlende Lagenangaben verwenden Standardwerte. Schichtdicken und Oberfläche prüfen. Zeichnungen, Kupfertext, Teardrops, Beschaffungsdaten und Ausschlüsse aus Stückliste und Bestückung entfallen. Gespeicherte Füllungen folgen KiCad-Regeln. Vor Fertigung Abstände und Verbindungen prüfen.",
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
