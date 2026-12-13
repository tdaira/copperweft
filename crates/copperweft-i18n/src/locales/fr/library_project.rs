//! French for `copperweft-library` and `copperweft-project`.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    (
        "Pad {pad} has no matching pin in the symbol",
        "La pastille {pad} n'a pas de broche correspondante dans le symbole",
    ),
    (
        "Pin {pin} has no matching pad in the footprint",
        "La broche {pin} n'a pas de pastille correspondante dans l'empreinte",
    ),
    (
        "Pin {pin} ({name}) has no matching pad in the footprint",
        "La broche {pin} ({name}) n'a pas de pastille correspondante dans l'empreinte",
    ),
    (
        "There is no datasheet URL",
        "Il n'y a pas d'URL de fiche technique",
    ),
    (
        "{by} authored this part from the datasheet, but no evidence (page or figure number) is recorded",
        "{by} a créé ce composant d'après la fiche technique, mais aucune justification (numéro de page ou de figure) n'est consignée",
    ),
    (
        "The footprint has something that could not be read completely: {detail}",
        "L'empreinte contient un élément qui n'a pas pu être lu entièrement\u{a0}: {detail}",
    ),
    (
        "The contents of {reference} differ from the record (recorded {recorded}, actual {actual})",
        "Le contenu de {reference} diffère de ce qui est consigné (consigné {recorded}, réel {actual})",
    ),
];
