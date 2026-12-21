//! French for `copperweft-io-kicad` and `copperweft-place`.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    (
        "Select .kicad_sch to link a flat sheet to its matching PCB. Connections come from the PCB. Sheet placement rules are omitted. Project files import class dimensions, exact assignments and selected minima. Other rules and missing stackup values use defaults. Verify layer thicknesses and finish. Drawings, copper text, teardrops, sourcing and BOM/placement exclusions are omitted. Cached fills use KiCad rules. Check clearances and connectivity before fabrication.",
        "Choisissez .kicad_sch pour lier une feuille sans hiérarchie à sa carte. Les connexions proviennent de la carte. Les règles de placement par feuille sont omises. Le projet fournit les dimensions des classes, les affectations exactes et certains minima. Les autres règles et les valeurs manquantes de l’empilage prennent les valeurs par défaut. Vérifiez les épaisseurs et la finition. Dessins, textes sur cuivre, gouttes, achats et exclusions de nomenclature et de placement omis. Les remplissages enregistrés suivent les règles KiCad. Vérifiez les espacements et connexions avant fabrication.",
    ),
    (
        "Import a KiCad board into a new project. Save changes first.",
        "Importer une carte KiCad dans un nouveau projet. Enregistrez d’abord les modifications.",
    ),
    (
        "Cannot represent the slot drill {width}×{height} of pad {pad}",
        "Impossible de représenter le perçage oblong {width}×{height} de la pastille {pad}",
    ),
    (
        "The custom shape of pad {pad} is split into {pieces} islands",
        "La forme personnalisée de la pastille {pad} est divisée en {pieces} îlots",
    ),
    (
        "Cannot represent the zone connection setting {setting} of pad {pad}",
        "Impossible de représenter le réglage de connexion aux zones {setting} de la pastille {pad}",
    ),
    (
        "Cannot represent the attribute {attribute} of pad {pad}",
        "Impossible de représenter l'attribut {attribute} de la pastille {pad}",
    ),
];
