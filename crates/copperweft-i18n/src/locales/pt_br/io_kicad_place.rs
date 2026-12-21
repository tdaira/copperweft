//! Brazilian Portuguese for `copperweft-io-kicad` and `copperweft-place`.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    (
        "Board only. A project imports net class dimensions and exact assignments. Other rules and stackup use defaults. Drawings, copper text, teardrops, sourcing and BOM/placement exclusions are omitted. Check cached fills and connectivity before fabrication.",
        "Somente a placa. O projeto fornece dimensões de classes de rede e atribuições exatas. Demais regras e empilhamento padrão. Desenhos, texto em cobre, gotas, compras e exclusões de BOM e montagem são omitidos. Confira preenchimentos salvos e conexões antes da fabricação.",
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
