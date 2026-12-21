//! German for `copperweft-io-kicad` and `copperweft-place`.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    (
        "Board only. Default rules and stackup. Drawings, copper text, teardrops, zone fills, sourcing and BOM/placement exclusions are omitted. Refill zones and check connectivity before fabrication.",
        "Nur die Platine. Standardregeln und Standardlagenaufbau. Zeichnungen, Kupfertext, Teardrops, Zonenfüllungen, Beschaffungsdaten und Ausschlüsse aus Stückliste und Bestückung entfallen. Vor der Fertigung Zonen neu füllen und Verbindungen prüfen.",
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
