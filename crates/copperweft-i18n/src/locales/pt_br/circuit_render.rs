//! Brazilian Portuguese for `copperweft-circuit` and `copperweft-render`.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    (
        "Net {net} has only {count} pin(s)",
        "A rede {net} tem apenas {count} pino(s)",
    ),
    (
        "{pin} is a pad that symbol {symbol} does not have",
        "{pin} é um pad que o símbolo {symbol} não tem",
    ),
    (
        "Net {net} has {count} driving pins",
        "A rede {net} tem {count} pinos de acionamento",
    ),
    (
        "Net {net} has {count} pins that supply power",
        "A rede {net} tem {count} pinos que fornecem alimentação",
    ),
    (
        "A pin that must not be connected is on net {net}",
        "Um pino que não deve ser conectado está na rede {net}",
    ),
    (
        "Net {net} has only power-receiving pins and no source",
        "A rede {net} tem apenas pinos que recebem alimentação e nenhuma fonte",
    ),
    (
        "Net {net} has only inputs and no pin that drives it",
        "A rede {net} tem apenas entradas e nenhum pino que a acione",
    ),
    (
        "Power and GND are drawn as a symbol on each pin, not as wires",
        "Alimentação e GND são desenhados como um símbolo em cada pino, não como fios",
    ),
    (
        "A net with 4 or more pins is drawn with name labels, not wires",
        "Uma rede com 4 ou mais pinos é desenhada com rótulos de nome, não com fios",
    ),
    (
        "No branch can reach the third pin (the way out of the pin is blocked; clear it and the wire appears)",
        "Nenhum ramo consegue chegar ao terceiro pino (a saída do pino está bloqueada; libere-a e o fio aparece)",
    ),
    (
        "The net has a pin of a component that is not on the sheet",
        "A rede tem um pino de um componente que não está na folha",
    ),
    (
        "A connection across blocks (frames) is drawn with name labels, not wires",
        "Uma conexão entre blocos (quadros) é desenhada com rótulos de nome, não com fios",
    ),
    (
        "The way out of a pin is blocked, so no wire can pass (clear the way out of the pin and the wire appears)",
        "A saída de um pino está bloqueada, então nenhum fio pode passar (libere a saída do pino e o fio aparece)",
    ),
];
