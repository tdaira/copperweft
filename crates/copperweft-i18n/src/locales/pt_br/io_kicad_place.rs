//! Brazilian Portuguese for `copperweft-io-kicad` and `copperweft-place`.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    (
        "Select .kicad_sch to link a flat sheet to its matching PCB. Connections come from the PCB. Sheet placement rules are omitted. Project files import class dimensions, exact assignments and selected minima. Other rules and missing stackup values use defaults. Verify layer thicknesses and finish. Drawings, copper text, teardrops, sourcing and BOM/placement exclusions are omitted. Cached fills use KiCad rules. Check clearances and connectivity before fabrication.",
        "Escolha .kicad_sch para vincular uma folha sem hierarquia à placa correspondente. As conexões vêm da placa. Regras de posicionamento por folha são omitidas. O projeto fornece dimensões de classes, atribuições exatas e alguns mínimos. As demais regras e os dados ausentes do empilhamento usam valores padrão. Confira as espessuras e o acabamento. Desenhos, texto em cobre, gotas, compras e exclusões de BOM e montagem são omitidos. Os preenchimentos salvos usam regras do KiCad. Confira as folgas e conexões antes da fabricação.",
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
