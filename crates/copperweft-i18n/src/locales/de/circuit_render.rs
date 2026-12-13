//! German for `copperweft-circuit` and `copperweft-render`.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    (
        "Net {net} has only {count} pin(s)",
        "Netz {net} hat nur {count} Pin(s)",
    ),
    (
        "{pin} is a pad that symbol {symbol} does not have",
        "{pin} ist ein Pad, das Symbol {symbol} nicht hat",
    ),
    (
        "Net {net} has {count} driving pins",
        "Netz {net} hat {count} treibende Pins",
    ),
    (
        "Net {net} has {count} pins that supply power",
        "Netz {net} hat {count} speisende Pins",
    ),
    (
        "A pin that must not be connected is on net {net}",
        "Ein Pin, der nicht verbunden werden darf, liegt an Netz {net}",
    ),
    (
        "Net {net} has only power-receiving pins and no source",
        "Netz {net} hat nur Versorgungseingänge und keine Quelle",
    ),
    (
        "Net {net} has only inputs and no pin that drives it",
        "Netz {net} hat nur Eingänge und keinen Pin, der es treibt",
    ),
    (
        "Power and GND are drawn as a symbol on each pin, not as wires",
        "Versorgung und GND werden als Symbol an jedem Pin gezeichnet, nicht als Linien",
    ),
    (
        "A net with 4 or more pins is drawn with name labels, not wires",
        "Ein Netz mit 4 oder mehr Pins wird mit Namenslabels gezeichnet, nicht mit Linien",
    ),
    (
        "No branch can reach the third pin (the way out of the pin is blocked; clear it and the wire appears)",
        "Zum dritten Pin lässt sich kein Abzweig führen (der Ausgang des Pins ist versperrt; wird er frei, erscheint die Linie)",
    ),
    (
        "The net has a pin of a component that is not on the sheet",
        "Das Netz hat einen Pin eines Bauteils, das nicht auf dem Blatt ist",
    ),
    (
        "A connection across blocks (frames) is drawn with name labels, not wires",
        "Eine Verbindung über Blöcke (Rahmen) hinweg wird mit Namenslabels gezeichnet, nicht mit Linien",
    ),
    (
        "The way out of a pin is blocked, so no wire can pass (clear the way out of the pin and the wire appears)",
        "Der Ausgang eines Pins ist versperrt, sodass keine Linie hindurchpasst (wird der Ausgang des Pins frei, erscheint die Linie)",
    ),
];
