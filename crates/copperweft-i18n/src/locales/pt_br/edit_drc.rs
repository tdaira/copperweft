//! Brazilian Portuguese for `copperweft-edit` and `copperweft-drc`.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    ("Undo: {label}", "Desfazer: {label}"),
    ("Lock", "Travar"),
    ("Unlock", "Destravar"),
    (
        "The segment to move was not found",
        "O segmento a mover não foi encontrado",
    ),
    (
        "A locked track cannot be moved (unlock it first)",
        "Uma trilha travada não pode ser movida (destrave-a primeiro)",
    ),
    (
        "It cannot be moved that far (it would pass a connection on the way, or the segment would flip over)",
        "Não é possível mover até aí (passaria por uma conexão no caminho, ou o segmento se inverteria)",
    ),
    (
        "{item} is inside {keepout}",
        "{item} está dentro de {keepout}",
    ),
    (
        "{a} and {b} are closer than {clearance}",
        "{a} e {b} estão a menos de {clearance} de distância",
    ),
    (
        "{item}: annular ring {annular} is below the minimum {limit}",
        "{item}: o anel anular {annular} está abaixo do mínimo {limit}",
    ),
    (
        "{item}: drill diameter {drill} is below the minimum {limit}",
        "{item}: o diâmetro do furo {drill} está abaixo do mínimo {limit}",
    ),
    (
        "{item}: track width {width} is below the fabrication minimum {limit}",
        "{item}: a largura de trilha {width} está abaixo do mínimo de fabricação {limit}",
    ),
    (
        "{a} and {b} are closer than the fabrication minimum {limit}",
        "{a} e {b} estão a menos do mínimo de fabricação {limit} de distância",
    ),
    (
        "The holes of {a} and {b} are {distance} apart, less than the minimum {limit}",
        "Os furos de {a} e {b} estão a {distance} um do outro, menos que o mínimo {limit}",
    ),
    (
        "{via} is drilled in the land of {pad}: the hole draws the solder away (move it off the land, or have the fab fill and cap it)",
        "{via} está furada na ilha de {pad}: o furo puxa a solda (mova-a para fora da ilha ou peça ao fabricante para preencher e tampar)",
    ),
    (
        "{item} is within {clearance} of the board edge",
        "{item} está a menos de {clearance} da borda da placa",
    ),
    (
        "{item} cannot be placed here (rule '{rule}')",
        "Não é possível colocar {item} aqui (regra “{rule}”)",
    ),
    (
        "{item} is not connected to the other copper of net '{net}'",
        "{item}: sem conexão com o restante do cobre da rede “{net}”",
    ),
];
