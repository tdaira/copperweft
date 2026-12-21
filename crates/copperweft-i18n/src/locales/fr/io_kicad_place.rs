//! French for `copperweft-io-kicad` and `copperweft-place`.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    (
        "Board only. Default rules and stackup. Drawings, copper text, teardrops, zone fills, sourcing and BOM/placement exclusions are omitted. Refill zones and check connectivity before fabrication.",
        "Carte seule. Règles et empilage par défaut. Dessins, textes sur cuivre, gouttes, remplissages de zones, données d’achat et exclusions de nomenclature et de placement omis. Remplissez les zones et vérifiez les connexions avant fabrication.",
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
