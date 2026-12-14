//! German for `copperweft-edit` and `copperweft-drc`.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    ("Undo: {label}", "Rückgängig: {label}"),
    ("Lock", "Sperren"),
    ("Unlock", "Entsperren"),
    (
        "The segment to move was not found",
        "Das zu verschiebende Segment wurde nicht gefunden",
    ),
    (
        "A locked track cannot be moved (unlock it first)",
        "Eine gesperrte Leiterbahn kann nicht verschoben werden (zuerst entsperren)",
    ),
    (
        "It cannot be moved that far (it would pass a connection on the way, or the segment would flip over)",
        "So weit lässt es sich nicht verschieben (es würde unterwegs eine Verbindung passieren, oder das Segment würde umklappen)",
    ),
    (
        "{item} is inside {keepout}",
        "{item} liegt innerhalb von {keepout}",
    ),
    (
        "{a} and {b} are closer than {clearance}",
        "{a} und {b} liegen näher beieinander als {clearance}",
    ),
    (
        "{item}: annular ring {annular} is below the minimum {limit}",
        "{item}: Restring {annular} unterschreitet das Minimum {limit}",
    ),
    (
        "{item}: drill diameter {drill} is below the minimum {limit}",
        "{item}: Bohrdurchmesser {drill} unterschreitet das Minimum {limit}",
    ),
    (
        "{item}: track width {width} is below the fabrication minimum {limit}",
        "{item}: Leiterbahnbreite {width} unterschreitet das Fertigungsminimum {limit}",
    ),
    (
        "{a} and {b} are closer than the fabrication minimum {limit}",
        "{a} und {b} liegen näher beieinander als das Fertigungsminimum {limit}",
    ),
    (
        "The holes of {a} and {b} are {distance} apart, less than the minimum {limit}",
        "Die Bohrungen von {a} und {b} liegen {distance} auseinander, weniger als das Minimum {limit}",
    ),
    (
        "{via} is drilled in the land of {pad}: the hole draws the solder away (move it off the land, or have the fab fill and cap it)",
        "{via} ist im Lötpad von {pad} gebohrt: Die Bohrung zieht das Lot ab (aus dem Pad verschieben oder vom Fertiger füllen und deckeln lassen)",
    ),
    (
        "{item} is within {clearance} of the board edge",
        "{item} liegt näher als {clearance} am Platinenrand",
    ),
    (
        "{item} cannot be placed here (rule '{rule}')",
        "{item} darf hier nicht platziert werden (Regel „{rule}“)",
    ),
    (
        "{item} is not connected to the other copper of net '{net}'",
        "{item} ist nicht mit dem übrigen Kupfer von Netz „{net}“ verbunden",
    ),
];
