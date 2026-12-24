//! Brazilian Portuguese for `copperweft-io-kicad` and `copperweft-place`.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    (
        "Opening the imported project…",
        "Abrindo o projeto importado…",
    ),
    (
        "Courtyards converted to bounding boxes",
        "Áreas de ocupação convertidas em retângulos delimitadores",
    ),
    ("KiCad compatibility check", "Compatibilidade com KiCad"),
    (
        "Resolve errors before importing.",
        "Corrija os erros antes de importar.",
    ),
    (
        "I accept the listed omissions.",
        "Aceito as omissões indicadas.",
    ),
    ("Copy report", "Copiar relatório"),
    ("Import KiCad project", "Importar projeto KiCad"),
    (
        "Import report saved in kicad-import.json",
        "Relatório salvo em kicad-import.json",
    ),
    (
        "Project rules (estimate) {errors} · Copperweft DRC {total} · Unrouted {open}",
        "Regras do projeto (estimativa) {errors} · Copperweft DRC {total} · Sem roteamento {open}",
    ),
    (
        "Project estimate unavailable",
        "Estimativa do projeto indisponível",
    ),
    (
        "Components {parts} · Nets {nets} · Tracks {tracks} · Vias {vias}",
        "Componentes {parts} · Redes {nets} · Trilhas {tracks} · Vias {vias}",
    ),
    ("Blocking errors", "Erros impeditivos"),
    ("Omitted data", "Dados omitidos"),
    ("Conversions and defaults", "Conversões e valores padrão"),
    ("Copperweft DRC", "DRC do Copperweft"),
    (
        "Copperweft DRC errors {errors} · Unrouted {open}. KiCad DRC was not run.",
        "Erros DRC do Copperweft {errors} · Sem roteamento {open}. O DRC do KiCad não foi executado.",
    ),
    (
        "Custom design rules omitted",
        "Regras personalizadas omitidas",
    ),
    ("Unspecified finish uses HASL", "Acabamento HASL padrão"),
    (
        "Dielectric plies combined",
        "Subcamadas dielétricas combinadas",
    ),
    ("Default dielectric permittivity", "Permissividade padrão"),
    ("Standard stackup used", "Empilhamento padrão"),
    ("Arcs converted to polylines", "Arcos em polilinhas"),
    (
        "Curved edges converted to polylines",
        "Bordas curvas em polilinhas",
    ),
    ("Copper text omitted", "Texto em cobre omitido"),
    ("Drawings or groups omitted", "Desenhos ou grupos omitidos"),
    ("Generated teardrops omitted", "Gotas omitidas"),
    (
        "Sheet placement rules omitted",
        "Regras de posicionamento por folha omitidas",
    ),
    ("Zones split by layer", "Zonas separadas por camada"),
    ("BOM exclusions omitted", "Exclusões da BOM omitidas"),
    (
        "Placement exclusions omitted",
        "Exclusões de montagem omitidas",
    ),
    (
        "Custom footprint properties omitted",
        "Propriedades adicionais de footprint omitidas",
    ),
    (
        "Schematic omitted in board-only mode",
        "Esquema omitido ao importar somente a placa",
    ),
    (
        "Hierarchical sheets omitted",
        "Folhas hierárquicas omitidas",
    ),
    (
        "Hierarchical sheets flattened into one sheet. Child drawings and wiring omitted",
        "As folhas são agrupadas. Desenhos e trajetos das folhas secundárias são omitidos.",
    ),
    (
        "Power or schematic-only symbols omitted",
        "Símbolos de alimentação ou exclusivos do esquema omitidos",
    ),
    (
        "Sheet labels, marks or drawings omitted",
        "Rótulos, marcas ou desenhos omitidos",
    ),
    (
        "Wire paths omitted. Connectivity comes from the PCB",
        "Traçado omitido. Conexões da placa",
    ),
    (
        "Multiple units grouped by reference",
        "Unidades agrupadas por referência",
    ),
    (
        "Copperweft rule defaults used",
        "Regras padrão do Copperweft",
    ),
    ("Board rules omitted", "Regras de placa omitidas"),
    (
        "Net class fields omitted",
        "Campos de classe de rede omitidos",
    ),
    (
        "Project rules omitted in PCB-only mode",
        "Regras do projeto omitidas ao importar somente PCB",
    ),
    ("Unrouted connections", "Conexões não roteadas"),
    (
        "Select .kicad_sch to link a schematic to its matching PCB. Connections come from the PCB. Sheet placement rules are omitted. Project files import class dimensions, exact assignments and selected minima. Other rules and missing stackup values use defaults. Verify layer thicknesses and finish. Drawings, copper text, teardrops, sourcing and BOM/placement exclusions are omitted. Cached fills use KiCad rules. Check clearances and connectivity before fabrication.",
        "Escolha .kicad_sch para vincular um esquema à placa correspondente. As conexões vêm da placa. Regras de posicionamento por folha são omitidas. O projeto fornece dimensões de classes, atribuições exatas e alguns mínimos. As demais regras e os dados ausentes do empilhamento usam valores padrão. Confira as espessuras e o acabamento. Desenhos, texto em cobre, gotas, compras e exclusões de BOM e montagem são omitidos. Os preenchimentos salvos usam regras do KiCad. Confira as folgas e conexões antes da fabricação.",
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
