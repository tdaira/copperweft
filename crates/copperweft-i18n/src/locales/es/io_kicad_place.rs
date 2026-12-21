//! Spanish for `copperweft-io-kicad` and `copperweft-place`.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    (
        "Select .kicad_sch to link a flat sheet to its matching PCB. Connections come from the PCB. Sheet placement rules are omitted. Project files import class dimensions, exact assignments and selected minima. Other rules and missing stackup values use defaults. Verify layer thicknesses and finish. Drawings, copper text, teardrops, sourcing and BOM/placement exclusions are omitted. Cached fills use KiCad rules. Check clearances and connectivity before fabrication.",
        "Seleccione .kicad_sch para vincular una hoja plana con su placa. Las conexiones proceden de la placa. Se omiten las reglas de colocación por hoja. El proyecto aporta dimensiones de clases, asignaciones exactas y algunos mínimos. Las demás reglas y los datos de apilado ausentes usan valores predeterminados. Verifique espesores y acabado. Se omiten dibujos, texto en cobre, lágrimas, compras y exclusiones de BOM y montaje. Los rellenos guardados usan reglas de KiCad. Verifique distancias y conexiones antes de fabricar.",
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
