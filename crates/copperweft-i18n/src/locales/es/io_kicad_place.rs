//! Spanish for `copperweft-io-kicad` and `copperweft-place`.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    (
        "Board only. A project imports net class dimensions and exact assignments. Other rules and stackup use defaults. Drawings, copper text, teardrops, sourcing and BOM/placement exclusions are omitted. Check cached fills and connectivity before fabrication.",
        "Solo la placa. El proyecto aporta dimensiones de clases de red y asignaciones exactas. Otras reglas y apilado predeterminados. Se omiten dibujos, texto en cobre, lágrimas, compras y exclusiones de BOM y montaje. Verifique rellenos guardados y conexiones antes de fabricar.",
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
