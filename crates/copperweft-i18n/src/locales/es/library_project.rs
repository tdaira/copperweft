//! Spanish for `copperweft-library` and `copperweft-project`.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    (
        "Pad {pad} has no matching pin in the symbol",
        "El pad {pad} no tiene un pin correspondiente en el símbolo",
    ),
    (
        "Pin {pin} has no matching pad in the footprint",
        "El pin {pin} no tiene un pad correspondiente en la huella",
    ),
    (
        "Pin {pin} ({name}) has no matching pad in the footprint",
        "El pin {pin} ({name}) no tiene un pad correspondiente en la huella",
    ),
    (
        "There is no datasheet URL",
        "No hay URL de la hoja de datos",
    ),
    (
        "{by} authored this part from the datasheet, but no evidence (page or figure number) is recorded",
        "{by} creó este componente a partir de la hoja de datos, pero no se registró ninguna evidencia (número de página o de figura)",
    ),
    (
        "The footprint has something that could not be read completely: {detail}",
        "La huella contiene algo que no pudo leerse por completo: {detail}",
    ),
    (
        "The contents of {reference} differ from the record (recorded {recorded}, actual {actual})",
        "El contenido de {reference} difiere del registro (registrado {recorded}, real {actual})",
    ),
];
