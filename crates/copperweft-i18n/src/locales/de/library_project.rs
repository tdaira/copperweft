//! German for `copperweft-library` and `copperweft-project`.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    (
        "Pad {pad} has no matching pin in the symbol",
        "Pad {pad} hat keinen passenden Pin im Symbol",
    ),
    (
        "Pin {pin} has no matching pad in the footprint",
        "Pin {pin} hat kein passendes Pad im Footprint",
    ),
    (
        "Pin {pin} ({name}) has no matching pad in the footprint",
        "Pin {pin} ({name}) hat kein passendes Pad im Footprint",
    ),
    ("There is no datasheet URL", "Es gibt keine Datenblatt-URL"),
    (
        "{by} authored this part from the datasheet, but no evidence (page or figure number) is recorded",
        "{by} hat dieses Bauteil nach dem Datenblatt erstellt, aber es ist kein Beleg (Seiten- oder Abbildungsnummer) vermerkt",
    ),
    (
        "The footprint has something that could not be read completely: {detail}",
        "Der Footprint enthält etwas, das nicht vollständig gelesen werden konnte: {detail}",
    ),
    (
        "The contents of {reference} differ from the record (recorded {recorded}, actual {actual})",
        "Der Inhalt von {reference} weicht vom Eintrag ab (eingetragen {recorded}, tatsächlich {actual})",
    ),
];
