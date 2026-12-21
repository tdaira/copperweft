//! German for `copperweft-io-kicad` and `copperweft-place`.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    (
        "Board only. A project imports net class dimensions and exact assignments. Other rules and stackup use defaults. Drawings, copper text, teardrops, sourcing and BOM/placement exclusions are omitted. Check cached fills and connectivity before fabrication.",
        "Nur Platine. Projektdateien liefern Netzklassenmaße und exakte Zuordnungen. Sonstige Regeln und Lagenaufbau bleiben Standard. Zeichnungen, Kupfertext, Teardrops, Beschaffungsdaten und Ausschlüsse aus Stückliste und Bestückung entfallen. Vor Fertigung gespeicherte Füllungen und Verbindungen prüfen.",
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
