//! Spanish for `copperweft-io-kicad` and `copperweft-place`.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    (
        "Opening the imported project…",
        "Abriendo el proyecto importado…",
    ),
    (
        "Courtyards converted to bounding boxes",
        "Patios convertidos en rectángulos delimitadores",
    ),
    ("KiCad compatibility check", "Compatibilidad con KiCad"),
    (
        "Resolve errors before importing.",
        "Corrija los errores antes de importar.",
    ),
    (
        "I accept the listed omissions.",
        "Acepto las omisiones indicadas.",
    ),
    ("Copy report", "Copiar informe"),
    ("Import KiCad project", "Importar proyecto KiCad"),
    (
        "Import report saved in kicad-import.json",
        "Informe guardado en kicad-import.json",
    ),
    (
        "Project rules (estimate) {errors} · Copperweft DRC {total} · Unrouted {open}",
        "Reglas del proyecto (estimación) {errors} · Copperweft DRC {total} · Sin enrutar {open}",
    ),
    (
        "Project estimate unavailable",
        "Estimación del proyecto no disponible",
    ),
    (
        "Components {parts} · Nets {nets} · Tracks {tracks} · Vias {vias}",
        "Componentes {parts} · Redes {nets} · Pistas {tracks} · Vías {vias}",
    ),
    ("Blocking errors", "Errores bloqueantes"),
    ("Omitted data", "Datos omitidos"),
    (
        "Conversions and defaults",
        "Conversiones y valores predeterminados",
    ),
    ("Copperweft DRC", "DRC de Copperweft"),
    (
        "Copperweft DRC errors {errors} · Unrouted {open}. KiCad DRC was not run.",
        "Errores DRC de Copperweft {errors} · Sin enrutar {open}. No se ejecutó el DRC de KiCad.",
    ),
    (
        "Custom design rules omitted",
        "Reglas personalizadas omitidas",
    ),
    ("Unspecified finish uses HASL", "Acabado HASL por defecto"),
    (
        "Dielectric plies combined",
        "Subcapas dieléctricas combinadas",
    ),
    (
        "Default dielectric permittivity",
        "Permitividad predeterminada",
    ),
    ("Standard stackup used", "Apilado estándar"),
    ("Arcs converted to polylines", "Arcos a polilíneas"),
    (
        "Curved edges converted to polylines",
        "Bordes curvos a polilíneas",
    ),
    ("Copper text omitted", "Texto en cobre omitido"),
    ("Drawings or groups omitted", "Dibujos o grupos omitidos"),
    ("Generated teardrops omitted", "Lágrimas omitidas"),
    (
        "Sheet placement rules omitted",
        "Reglas de colocación por hoja omitidas",
    ),
    ("Zones split by layer", "Zonas separadas por capa"),
    ("BOM exclusions omitted", "Exclusiones de BOM omitidas"),
    (
        "Placement exclusions omitted",
        "Exclusiones de montaje omitidas",
    ),
    (
        "Custom footprint properties omitted",
        "Propiedades adicionales de huella omitidas",
    ),
    (
        "Schematic omitted in board-only mode",
        "Esquema omitido al importar solo la placa",
    ),
    ("Hierarchical sheets omitted", "Hojas jerárquicas omitidas"),
    (
        "Hierarchical sheets flattened into one sheet. Child drawings and wiring omitted",
        "Las hojas se combinan en una. Se omiten los dibujos y trazados de las hojas secundarias.",
    ),
    (
        "Power or schematic-only symbols omitted",
        "Símbolos de alimentación o exclusivos del esquema omitidos",
    ),
    (
        "Sheet labels, marks or drawings omitted",
        "Etiquetas, marcas o dibujos omitidos",
    ),
    (
        "Wire paths omitted. Connectivity comes from the PCB",
        "Trazado omitido. Conexiones de la placa",
    ),
    (
        "Multiple units grouped by reference",
        "Unidades agrupadas por referencia",
    ),
    (
        "Copperweft rule defaults used",
        "Reglas predeterminadas de Copperweft",
    ),
    ("Board rules omitted", "Reglas de placa omitidas"),
    (
        "Net class fields omitted",
        "Campos de clase de red omitidos",
    ),
    (
        "Project rules omitted in PCB-only mode",
        "Reglas del proyecto omitidas en modo solo PCB",
    ),
    ("Unrouted connections", "Conexiones sin enrutar"),
    (
        "Select .kicad_sch to link a schematic to its matching PCB. Connections come from the PCB. Sheet placement rules are omitted. Project files import class dimensions, exact assignments and selected minima. Other rules and missing stackup values use defaults. Verify layer thicknesses and finish. Drawings, copper text, teardrops, sourcing and BOM/placement exclusions are omitted. Cached fills use KiCad rules. Check clearances and connectivity before fabrication.",
        "Seleccione .kicad_sch para vincular un esquema con su placa. Las conexiones proceden de la placa. Se omiten las reglas de colocación por hoja. El proyecto aporta dimensiones de clases, asignaciones exactas y algunos mínimos. Las demás reglas y los datos de apilado ausentes usan valores predeterminados. Verifique espesores y acabado. Se omiten dibujos, texto en cobre, lágrimas, compras y exclusiones de BOM y montaje. Los rellenos guardados usan reglas de KiCad. Verifique distancias y conexiones antes de fabricar.",
    ),
    (
        "Import a KiCad board into a new project. Save changes first.",
        "Importar una placa KiCad en un proyecto nuevo. Guarde primero los cambios.",
    ),
    (
        "Cannot represent the slot drill {width}×{height} of pad {pad}",
        "No se puede representar el taladro ranurado {width}×{height} del pad {pad}",
    ),
    (
        "The custom shape of pad {pad} is split into {pieces} islands",
        "La forma personalizada del pad {pad} está dividida en {pieces} islas",
    ),
    (
        "Cannot represent the zone connection setting {setting} of pad {pad}",
        "No se puede representar el ajuste de conexión a zona {setting} del pad {pad}",
    ),
    (
        "Cannot represent the attribute {attribute} of pad {pad}",
        "No se puede representar el atributo {attribute} del pad {pad}",
    ),
];
