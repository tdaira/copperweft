//! French for `copperweft-io-kicad` and `copperweft-place`.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    (
        "Opening the imported project…",
        "Ouverture du projet importé…",
    ),
    (
        "Courtyards converted to bounding boxes",
        "Encombrements convertis en rectangles englobants",
    ),
    ("KiCad compatibility check", "Compatibilité KiCad"),
    (
        "Resolve errors before importing.",
        "Corrigez les erreurs avant l’import.",
    ),
    (
        "I accept the listed omissions.",
        "J’accepte les omissions indiquées.",
    ),
    ("Copy report", "Copier le rapport"),
    ("Import KiCad project", "Importer le projet KiCad"),
    (
        "Import report saved in kicad-import.json",
        "Rapport enregistré dans kicad-import.json",
    ),
    (
        "Project rules (estimate) {errors} · Copperweft DRC {total} · Unrouted {open}",
        "Règles du projet (estimation) {errors} · Copperweft DRC {total} · Non routées {open}",
    ),
    (
        "Project estimate unavailable",
        "Estimation du projet indisponible",
    ),
    (
        "Components {parts} · Nets {nets} · Tracks {tracks} · Vias {vias}",
        "Composants {parts} · Nets {nets} · Pistes {tracks} · Vias {vias}",
    ),
    ("Blocking errors", "Erreurs bloquantes"),
    ("Omitted data", "Données omises"),
    (
        "Conversions and defaults",
        "Conversions et valeurs par défaut",
    ),
    ("Copperweft DRC", "DRC de Copperweft"),
    (
        "Copperweft DRC errors {errors} · Unrouted {open}. KiCad DRC was not run.",
        "Erreurs DRC Copperweft {errors} · Non routées {open}. DRC KiCad non exécuté.",
    ),
    (
        "Custom design rules omitted",
        "Règles personnalisées omises",
    ),
    ("Unspecified finish uses HASL", "Finition HASL par défaut"),
    (
        "Dielectric plies combined",
        "Sous-couches diélectriques fusionnées",
    ),
    ("Default dielectric permittivity", "Permittivité par défaut"),
    ("Standard stackup used", "Empilage standard"),
    ("Arcs converted to polylines", "Arcs en polylignes"),
    (
        "Curved edges converted to polylines",
        "Contours courbes en polylignes",
    ),
    ("Copper text omitted", "Texte sur cuivre omis"),
    ("Drawings or groups omitted", "Dessins ou groupes omis"),
    ("Generated teardrops omitted", "Gouttes omises"),
    (
        "Sheet placement rules omitted",
        "Règles de placement par feuille omises",
    ),
    ("Zones split by layer", "Zones séparées par couche"),
    (
        "BOM exclusions omitted",
        "Exclusions de nomenclature omises",
    ),
    (
        "Placement exclusions omitted",
        "Exclusions de placement omises",
    ),
    (
        "Custom footprint properties omitted",
        "Propriétés supplémentaires d’empreinte omises",
    ),
    (
        "Schematic omitted in board-only mode",
        "Schéma omis en mode carte seule",
    ),
    (
        "Hierarchical sheets omitted",
        "Feuilles hiérarchiques omises",
    ),
    (
        "Hierarchical sheets flattened into one sheet. Child drawings and wiring omitted",
        "Les feuilles sont regroupées. Les dessins et tracés des sous-feuilles sont omis.",
    ),
    (
        "Power or schematic-only symbols omitted",
        "Symboles d’alimentation ou de schéma seuls omis",
    ),
    (
        "Sheet labels, marks or drawings omitted",
        "Étiquettes, marques ou dessins omis",
    ),
    (
        "Wire paths omitted. Connectivity comes from the PCB",
        "Tracé omis. Connexions issues de la carte",
    ),
    (
        "Multiple units grouped by reference",
        "Unités regroupées par référence",
    ),
    (
        "Copperweft rule defaults used",
        "Règles Copperweft par défaut",
    ),
    ("Board rules omitted", "Règles de carte omises"),
    ("Net class fields omitted", "Champs de classes de nets omis"),
    (
        "Project rules omitted in PCB-only mode",
        "Règles de projet omises en mode PCB seul",
    ),
    ("Unrouted connections", "Connexions non routées"),
    (
        "Select .kicad_sch to link a schematic to its matching PCB. Connections come from the PCB. Sheet placement rules are omitted. Project files import class dimensions, exact assignments and selected minima. Other rules and missing stackup values use defaults. Verify layer thicknesses and finish. Drawings, copper text, teardrops, sourcing and BOM/placement exclusions are omitted. Cached fills use KiCad rules. Check clearances and connectivity before fabrication.",
        "Choisissez .kicad_sch pour lier un schéma à sa carte. Les connexions proviennent de la carte. Les règles de placement par feuille sont omises. Le projet fournit les dimensions des classes, les affectations exactes et certains minima. Les autres règles et les valeurs manquantes de l’empilage prennent les valeurs par défaut. Vérifiez les épaisseurs et la finition. Dessins, textes sur cuivre, gouttes, achats et exclusions de nomenclature et de placement omis. Les remplissages enregistrés suivent les règles KiCad. Vérifiez les espacements et connexions avant fabrication.",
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
