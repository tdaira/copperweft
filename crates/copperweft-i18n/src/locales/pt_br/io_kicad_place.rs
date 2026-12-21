//! Brazilian Portuguese for `copperweft-io-kicad` and `copperweft-place`.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    (
        "Board only. Default rules and stackup. Drawings, copper text, teardrops, zone fills, sourcing and BOM/placement exclusions are omitted. Refill zones and check connectivity before fabrication.",
        "Somente a placa. Regras e empilhamento padrão. Desenhos, texto em cobre, gotas, preenchimentos de zonas, dados de compra e exclusões de BOM e montagem são omitidos. Preencha as zonas novamente e verifique as conexões antes da fabricação.",
    ),
    (
        "Import a KiCad board into a new project. Save changes first.",
        "Importar placa KiCad em um novo projeto. Salve as alterações primeiro.",
    ),
    (
        "Cannot represent the slot drill {width}×{height} of pad {pad}",
        "Não é possível representar o furo oblongo {width}×{height} do pad {pad}",
    ),
    (
        "The custom shape of pad {pad} is split into {pieces} islands",
        "A forma personalizada do pad {pad} está dividida em {pieces} ilhas",
    ),
    (
        "Cannot represent the zone connection setting {setting} of pad {pad}",
        "Não é possível representar a configuração de conexão com zona {setting} do pad {pad}",
    ),
    (
        "Cannot represent the attribute {attribute} of pad {pad}",
        "Não é possível representar o atributo {attribute} do pad {pad}",
    ),
];
