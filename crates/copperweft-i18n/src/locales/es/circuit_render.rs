//! Spanish for `copperweft-circuit` and `copperweft-render`.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    (
        "Net {net} has only {count} pin(s)",
        "La red {net} solo tiene {count} pin(es)",
    ),
    (
        "{pin} is a pad that symbol {symbol} does not have",
        "{pin} es un pad que el símbolo {symbol} no tiene",
    ),
    (
        "Net {net} has {count} driving pins",
        "La red {net} tiene {count} pines que la excitan",
    ),
    (
        "Net {net} has {count} pins that supply power",
        "La red {net} tiene {count} pines que suministran alimentación",
    ),
    (
        "A pin that must not be connected is on net {net}",
        "Un pin que no debe conectarse está en la red {net}",
    ),
    (
        "Net {net} has only power-receiving pins and no source",
        "La red {net} solo tiene pines que reciben alimentación y ninguna fuente",
    ),
    (
        "Net {net} has only inputs and no pin that drives it",
        "La red {net} solo tiene entradas y ningún pin que la excite",
    ),
    (
        "Power and GND are drawn as a symbol on each pin, not as wires",
        "La alimentación y GND se dibujan como un símbolo en cada pin, no como cables",
    ),
    (
        "A net with 4 or more pins is drawn with name labels, not wires",
        "Una red con 4 pines o más se dibuja con etiquetas de nombre, no con cables",
    ),
    (
        "No branch can reach the third pin (the way out of the pin is blocked; clear it and the wire appears)",
        "Ninguna rama puede llegar al tercer pin (la salida del pin está bloqueada; despéjela y aparecerá el cable)",
    ),
    (
        "The net has a pin of a component that is not on the sheet",
        "La red tiene un pin de un componente que no está en la hoja",
    ),
    (
        "A connection across blocks (frames) is drawn with name labels, not wires",
        "Una conexión entre bloques (marcos) se dibuja con etiquetas de nombre, no con cables",
    ),
    (
        "The way out of a pin is blocked, so no wire can pass (clear the way out of the pin and the wire appears)",
        "La salida de un pin está bloqueada y no puede pasar ningún cable (despeje la salida del pin y aparecerá el cable)",
    ),
];
