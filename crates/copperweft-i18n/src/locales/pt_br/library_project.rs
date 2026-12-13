//! Brazilian Portuguese for `copperweft-library` and `copperweft-project`.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    (
        "Pad {pad} has no matching pin in the symbol",
        "O pad {pad} não tem pino correspondente no símbolo",
    ),
    (
        "Pin {pin} has no matching pad in the footprint",
        "O pino {pin} não tem pad correspondente no footprint",
    ),
    (
        "Pin {pin} ({name}) has no matching pad in the footprint",
        "O pino {pin} ({name}) não tem pad correspondente no footprint",
    ),
    ("There is no datasheet URL", "Não há URL da folha de dados"),
    (
        "{by} authored this part from the datasheet, but no evidence (page or figure number) is recorded",
        "{by} criou esta peça a partir da folha de dados, mas nenhuma evidência (número de página ou de figura) foi registrada",
    ),
    (
        "The footprint has something that could not be read completely: {detail}",
        "O footprint tem algo que não pôde ser lido por completo: {detail}",
    ),
    (
        "The contents of {reference} differ from the record (recorded {recorded}, actual {actual})",
        "O conteúdo de {reference} difere do registro (registrado {recorded}, real {actual})",
    ),
];
