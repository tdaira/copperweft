//! Spanish for `copperweft-edit` and `copperweft-drc`.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    ("Undo: {label}", "Deshacer: {label}"),
    ("Lock", "Bloquear"),
    ("Unlock", "Desbloquear"),
    (
        "The segment to move was not found",
        "No se encontró el segmento que se quiere mover",
    ),
    (
        "A locked track cannot be moved (unlock it first)",
        "Una pista bloqueada no puede moverse (desbloquéela primero)",
    ),
    (
        "It cannot be moved that far (it would pass a connection on the way, or the segment would flip over)",
        "No puede moverse tan lejos (pasaría sobre una conexión por el camino o el segmento se invertiría)",
    ),
    (
        "{item} is inside {keepout}",
        "{item} está dentro de {keepout}",
    ),
    (
        "{a} and {b} are closer than {clearance}",
        "{a} y {b} están a menos de {clearance}",
    ),
    (
        "{item}: annular ring {annular} is below the minimum {limit}",
        "{item}: el anillo anular {annular} está por debajo del mínimo {limit}",
    ),
    (
        "{item}: drill diameter {drill} is below the minimum {limit}",
        "{item}: el diámetro de taladro {drill} está por debajo del mínimo {limit}",
    ),
    (
        "{item}: track width {width} is below the fabrication minimum {limit}",
        "{item}: el ancho de pista {width} está por debajo del mínimo de fabricación {limit}",
    ),
    (
        "{a} and {b} are closer than the fabrication minimum {limit}",
        "{a} y {b} están a menos del mínimo de fabricación {limit}",
    ),
    (
        "The holes of {a} and {b} are {distance} apart, less than the minimum {limit}",
        "Los taladros de {a} y {b} están a {distance}, menos que el mínimo {limit}",
    ),
    (
        "{via} is drilled in the land of {pad}: the hole draws the solder away (move it off the land, or have the fab fill and cap it)",
        "{via} está taladrada en la isla de {pad}: el orificio se lleva la soldadura (muévala fuera de la isla o pida al fabricante que la rellene y la tape)",
    ),
    (
        "{item} is within {clearance} of the board edge",
        "{item} está a menos de {clearance} del borde de la placa",
    ),
    (
        "{item} cannot be placed here (rule '{rule}')",
        "{item} no puede colocarse aquí (regla '{rule}')",
    ),
    (
        "{item} is not connected to the other copper of net '{net}'",
        "{item} no está conectado al resto del cobre de la red '{net}'",
    ),
];
