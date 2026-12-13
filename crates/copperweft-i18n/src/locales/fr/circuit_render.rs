//! French for `copperweft-circuit` and `copperweft-render`.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    (
        "Net {net} has only {count} pin(s)",
        "Le net {net} n'a que {count} broche(s)",
    ),
    (
        "{pin} is a pad that symbol {symbol} does not have",
        "{pin} est une pastille que le symbole {symbol} n'a pas",
    ),
    (
        "Net {net} has {count} driving pins",
        "Le net {net} est piloté par {count} broches",
    ),
    (
        "Net {net} has {count} pins that supply power",
        "Le net {net} a {count} broches qui fournissent l'alimentation",
    ),
    (
        "A pin that must not be connected is on net {net}",
        "Une broche qui ne doit pas être connectée se trouve sur le net {net}",
    ),
    (
        "Net {net} has only power-receiving pins and no source",
        "Le net {net} n'a que des broches recevant l'alimentation, sans source",
    ),
    (
        "Net {net} has only inputs and no pin that drives it",
        "Le net {net} n'a que des entrées et aucune broche qui le pilote",
    ),
    (
        "Power and GND are drawn as a symbol on each pin, not as wires",
        "L'alimentation et GND sont dessinés par un symbole sur chaque broche, pas par des fils",
    ),
    (
        "A net with 4 or more pins is drawn with name labels, not wires",
        "Un net de 4 broches ou plus est dessiné avec des étiquettes de nom, pas avec des fils",
    ),
    (
        "No branch can reach the third pin (the way out of the pin is blocked; clear it and the wire appears)",
        "Aucune branche ne peut atteindre la troisième broche (la sortie de la broche est obstruée\u{a0}; dégagez-la et le fil apparaîtra)",
    ),
    (
        "The net has a pin of a component that is not on the sheet",
        "Le net comporte une broche d'un composant absent de la feuille",
    ),
    (
        "A connection across blocks (frames) is drawn with name labels, not wires",
        "Une connexion entre blocs (cadres) est dessinée avec des étiquettes de nom, pas avec des fils",
    ),
    (
        "The way out of a pin is blocked, so no wire can pass (clear the way out of the pin and the wire appears)",
        "La sortie d'une broche est obstruée, aucun fil ne peut donc passer (dégagez la sortie de la broche et le fil apparaîtra)",
    ),
];
