//! French for `copperweft-edit` and `copperweft-drc`.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    ("Undo: {label}", "Annuler\u{a0}: {label}"),
    ("Lock", "Verrouiller"),
    ("Unlock", "Déverrouiller"),
    (
        "The segment to move was not found",
        "Le segment à déplacer est introuvable",
    ),
    (
        "A locked track cannot be moved (unlock it first)",
        "Une piste verrouillée ne peut pas être déplacée (déverrouillez-la d'abord)",
    ),
    (
        "It cannot be moved that far (it would pass a connection on the way, or the segment would flip over)",
        "Impossible de le déplacer aussi loin (il dépasserait une connexion en chemin, ou le segment se retournerait)",
    ),
    (
        "{item} is inside {keepout}",
        "{item} se trouve dans {keepout}",
    ),
    (
        "{a} and {b} are closer than {clearance}",
        "{a} et {b} sont plus proches que {clearance}",
    ),
    (
        "{item}: annular ring {annular} is below the minimum {limit}",
        "{item}\u{a0}: l'anneau annulaire {annular} est inférieur au minimum {limit}",
    ),
    (
        "{item}: drill diameter {drill} is below the minimum {limit}",
        "{item}\u{a0}: le diamètre de perçage {drill} est inférieur au minimum {limit}",
    ),
    (
        "{item}: track width {width} is below the fabrication minimum {limit}",
        "{item}\u{a0}: la largeur de piste {width} est inférieure au minimum de fabrication {limit}",
    ),
    (
        "{a} and {b} are closer than the fabrication minimum {limit}",
        "{a} et {b} sont plus proches que le minimum de fabrication {limit}",
    ),
    (
        "The holes of {a} and {b} are {distance} apart, less than the minimum {limit}",
        "Les trous de {a} et {b} sont distants de {distance}, moins que le minimum {limit}",
    ),
    (
        "{via} is drilled in the land of {pad}: the hole draws the solder away (move it off the land, or have the fab fill and cap it)",
        "{via} est percé dans la pastille de {pad} : le trou aspire la soudure (déplacez-le hors de la pastille, ou faites-le remplir et capuchonner par le fabricant)",
    ),
    (
        "{item} is within {clearance} of the board edge",
        "{item} est à moins de {clearance} du bord de la carte",
    ),
    (
        "{item} cannot be placed here (rule '{rule}')",
        "{item} ne peut pas être placé ici (règle «\u{a0}{rule}\u{a0}»)",
    ),
    (
        "{item} is not connected to the other copper of net '{net}'",
        "{item} n'est pas connecté au reste du cuivre du net «\u{a0}{net}\u{a0}»",
    ),
];
