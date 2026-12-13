//! French for the autoroute proposal and the schematic editor.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    ("The board is empty", "La carte est vide"),
    ("Autoroute", "Routage automatique"),
    ("Select", "Sélectionner"),
    ("Wire", "Fil"),
    ("not connected to anything", "non connectée"),
    ("{pin} ({name}) — {net}", "{pin} ({name}) — {net}"),
    (
        "Editing is not possible while the AI is working",
        "Édition impossible pendant que l'IA travaille",
    ),
    (
        "Cannot change: {why}",
        "Modification impossible\u{a0}: {why}",
    ),
    (
        ". Connected (labels with the same name), but no wire is drawn: {why}",
        ". Connecté (étiquettes de même nom), mais aucun fil n'est tracé\u{a0}: {why}",
    ),
    (
        "That is the same pin. Click a different pin",
        "C'est la même broche. Cliquez sur une autre broche",
    ),
    ("Connect {from} and {to}", "Connecter {from} et {to}"),
    ("Already connected ({name})", "Déjà connecté ({name})"),
    (
        "Connected {from} and {to} (new net {name}){note}",
        "{from} et {to} connectés (nouveau net {name}){note}",
    ),
    (
        "Connected {pin} to {name}{note}",
        "{pin} connecté à {name}{note}",
    ),
    (
        "Cannot merge {keep} and {gone}: both have tracks you routed, or zones, on the board. Remove one of them on the layout page first",
        "Impossible de fusionner {keep} et {gone}\u{a0}: les deux ont sur la carte des pistes que vous avez routées, ou des zones. Retirez d'abord l'un des deux sur la page d'implantation",
    ),
    (
        "Merged {gone} into {keep} (Ctrl+Z if that is wrong){note}",
        "{gone} fusionné dans {keep} (Ctrl+Z en cas d'erreur){note}",
    ),
    (
        "{pin} is not connected to anything",
        "{pin} n'est connecté à rien",
    ),
    (
        "Disconnect {pin} from {name}",
        "Déconnecter {pin} de {name}",
    ),
    (
        "Disconnected {pin} from {name}",
        "{pin} déconnecté de {name}",
    ),
    (
        "Remove {references} from the circuit",
        "Retirer {references} du circuit",
    ),
    (
        "Removed {references} from the circuit (also gone from the board; Ctrl+Z if that is wrong)",
        "{references} retiré du circuit (également supprimé de la carte\u{a0}; Ctrl+Z en cas d'erreur)",
    ),
    ("The value is unchanged", "La valeur est inchangée"),
    (
        "Set the value of {reference} to {value}",
        "Définir la valeur de {reference} à {value}",
    ),
    (
        "Changed the value of {reference} to {value}",
        "Valeur de {reference} changée en {value}",
    ),
    (
        "Save under a name first (the library is kept beside the project)",
        "Enregistrez d'abord sous un nom (la bibliothèque est conservée à côté du projet)",
    ),
    ("Library {path}: {why}", "Bibliothèque {path}\u{a0}: {why}"),
    (
        "Part {mpn} is not in the library",
        "Le composant {mpn} n'est pas dans la bibliothèque",
    ),
    (
        "Add {reference} ({mpn}) to the circuit",
        "Ajouter {reference} ({mpn}) au circuit",
    ),
    (
        "Added {reference} ({mpn}). Connect its pins with the wire tool (W)",
        "{reference} ({mpn}) ajouté. Connectez ses broches avec l'outil Fil (W)",
    ),
    (
        "Undid: moving {reference}",
        "Annulé\u{a0}: déplacement de {reference}",
    ),
    ("Nothing to undo", "Rien à annuler"),
    ("Undid: {label}", "Annulé\u{a0}: {label}"),
    (
        "Redid: moving {reference}",
        "Rétabli\u{a0}: déplacement de {reference}",
    ),
    ("Nothing to redo", "Rien à rétablir"),
    ("Redid: {label}", "Rétabli\u{a0}: {label}"),
    (
        "Nothing is selected to delete (click a component or a pin)",
        "Rien à supprimer n'est sélectionné (cliquez sur un composant ou une broche)",
    ),
    (
        "Select: click a component to select it, drag to move it. Click a pin to see what it connects to",
        "Sélection\u{a0}: cliquez sur un composant pour le sélectionner, faites glisser pour le déplacer. Cliquez sur une broche pour voir à quoi elle est connectée",
    ),
    (
        "Wire: click the two pins to connect, one after the other (Esc to cancel)",
        "Fil\u{a0}: cliquez successivement sur les deux broches à connecter (Esc pour annuler)",
    ),
    (
        "From {pin}. Click the pin to connect it to (Esc to cancel)",
        "Depuis {pin}. Cliquez sur la broche de destination (Esc pour annuler)",
    ),
    (
        "Cancelled. Click on a pin",
        "Annulé. Cliquez sur une broche",
    ),
    (
        "Click on a pin (a pin is the short line coming out of a component)",
        "Cliquez sur une broche (une broche est le petit trait qui sort d'un composant)",
    ),
    ("Pin {pin}", "Broche {pin}"),
    ("Disconnect from net", "Déconnecter du net"),
    (
        "Disconnect this pin from the net it is connected to (Del)",
        "Déconnecter cette broche du net auquel elle est connectée (Del)",
    ),
    (
        "To connect it, click this pin and the pin to connect it to with the wire tool (W).",
        "Pour la connecter, cliquez sur cette broche puis sur la broche de destination avec l'outil Fil (W).",
    ),
    (
        "{others} more selected. The one shown is the first.",
        "Autres éléments sélectionnés\u{a0}: {others}. Celui affiché est le premier.",
    ),
    ("{role} · {count} pins", "{role} · broches\u{a0}: {count}"),
    ("Net {name}", "Net {name}"),
    (
        "Change its role in the \"Nets\" tab.",
        "Changez son rôle dans l'onglet «\u{a0}Nets\u{a0}».",
    ),
    ("Nothing selected", "Aucune sélection"),
    (
        "Click a component to change its value, or a pin to see what it connects to. Connect with the wire tool (W); add components in the \"Components\" tab. Anything about the schematic as a whole is in the \"Overview\" tab.",
        "Cliquez sur un composant pour changer sa valeur, ou sur une broche pour voir à quoi elle est connectée. Connectez avec l'outil Fil (W)\u{a0}; ajoutez des composants dans l'onglet «\u{a0}Composants\u{a0}». Ce qui concerne le schéma dans son ensemble se trouve dans l'onglet «\u{a0}Général\u{a0}».",
    ),
    ("What the circuit contains", "Contenu du circuit"),
    ("Components", "Composants"),
    ("Nets", "Nets"),
    ("On the schematic", "Sur le schéma"),
    ("Arrangement", "Disposition"),
    (
        "Arranged automatically by functional block. Components you have moved stay where they are.",
        "Disposition automatique par bloc fonctionnel. Les composants que vous avez déplacés restent en place.",
    ),
    ("Rearrange the schematic", "Réarranger le schéma"),
    (
        "Rearrange automatically. Components you have moved stay where they are",
        "Réarranger automatiquement. Les composants que vous avez déplacés restent en place",
    ),
    ("Rearranged the schematic", "Schéma réarrangé"),
    ("Component {reference}", "Composant {reference}"),
    ("Value (e.g. 100nF)", "Valeur (p. ex. 100nF)"),
    ("Change value", "Changer la valeur"),
    ("Remove from circuit", "Retirer du circuit"),
    (
        "Remove this component from the circuit. It is removed from the board too (Del)",
        "Retirer ce composant du circuit. Il est aussi supprimé de la carte (Del)",
    ),
    ("Pins and connections", "Broches et connexions"),
    ("{count} pins", "Broches\u{a0}: {count}"),
    (
        "Add to the circuit from the library",
        "Ajouter au circuit depuis la bibliothèque",
    ),
    ("{count} parts", "Composants\u{a0}: {count}"),
    (
        "Filter by part number or description",
        "Filtrer par référence fabricant ou description",
    ),
    ("Reload", "Recharger"),
    (
        "Reload the library (library/ beside the project)",
        "Recharger la bibliothèque (library/ à côté du projet)",
    ),
    (
        "The library has no parts. Add some with \"Import a KiCad part\" below, or ask the AI.",
        "La bibliothèque ne contient aucun composant. Ajoutez-en avec «\u{a0}Importer un composant KiCad\u{a0}» ci-dessous, ou demandez à l'IA.",
    ),
    ("No part matches.", "Aucun composant ne correspond."),
    ("Add to the schematic", "Ajouter au schéma"),
    (
        "Select a part from the list above",
        "Sélectionnez un composant dans la liste ci-dessus",
    ),
    (
        "Placed at the centre of the view. Then drag it into place and connect its pins with the wire tool",
        "Placé au centre de la vue. Faites-le ensuite glisser en place et connectez ses broches avec l'outil Fil",
    ),
];
