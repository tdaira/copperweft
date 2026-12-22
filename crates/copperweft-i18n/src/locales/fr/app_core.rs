//! French for the application's core files.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    ("{path} does not exist", "{path} n'existe pas"),
    ("Opened the demo board", "Carte de démonstration ouverte"),
    ("Opened {path}", "{path} ouvert"),
    (
        "{status} ({count} footprints differ from the library)",
        "{status} (empreintes différentes de la bibliothèque\u{a0}: {count})",
    ),
    ("Could not open {path}", "Impossible d'ouvrir {path}"),
    (
        "{path} is not a Copperweft project. Starting with an empty board",
        "{path} n'est pas un projet Copperweft. Démarrage avec une carte vide",
    ),
    (
        "Creating a new project at {path}",
        "Création d'un nouveau projet dans {path}",
    ),
    ("New board", "Nouvelle carte"),
    (
        "Nothing to route ({failed} could not be routed)",
        "Rien à router (non routables\u{a0}: {failed})",
    ),
    (
        "Proposal: {count} changes",
        "Proposition\u{a0}: {count} modification(s)",
    ),
    ("Cannot route: {why}", "Routage impossible\u{a0}: {why}"),
    (
        "the routing grid's pitch is zero or negative",
        "le pas de la grille de routage est nul ou négatif",
    ),
    (
        "there is no area or no layer to route on",
        "aucune zone ou couche où router",
    ),
    (
        "the routing grid is too large ({nodes} cells); use a coarser pitch",
        "la grille de routage est trop grande ({nodes} cellules)\u{a0}; utilisez un pas plus grossier",
    ),
    (
        "Accepted {count} changes",
        "Modifications acceptées\u{a0}: {count}",
    ),
    (
        "Accepted {count} changes (refilled {filled} zones)",
        "Modifications acceptées\u{a0}: {count} (zones remplies à nouveau\u{a0}: {filled})",
    ),
    (
        "Cannot accept: {why}",
        "Acceptation impossible\u{a0}: {why}",
    ),
    ("No symbol", "Aucun symbole"),
    (
        "Enter where the symbols are (the place that holds `.kicad_sym`)",
        "Indiquez l'emplacement des symboles (le dossier contenant les `.kicad_sym`)",
    ),
    (
        "No `.kicad_sym` in {path}",
        "Aucun `.kicad_sym` dans {path}",
    ),
    (
        "{path} had no symbol matching this board's part numbers",
        "{path} ne contient aucun symbole correspondant aux références fabricant de cette carte",
    ),
    (
        "Imported {count} symbols",
        "Symboles importés\u{a0}: {count}",
    ),
    (
        "Cannot run ERC without symbols. Import them first",
        "ERC impossible sans symboles. Importez-les d'abord",
    ),
    (
        "ERC: {errors} errors / {warnings} warnings ({checked} nets decided, {skipped} undecided)",
        "ERC\u{a0}: erreurs {errors} / avertissements {warnings} (nets évalués\u{a0}: {checked}, non évalués\u{a0}: {skipped})",
    ),
    (
        "DRC could not run to the end",
        "Le DRC n'a pas pu aller jusqu'au bout",
    ),
    (
        "Enter a name to save under",
        "Indiquez un nom pour l'enregistrement",
    ),
    (
        "Cannot save: someone else is writing and the turn to write has not come. Wait a little, read again, and retry",
        "Enregistrement impossible\u{a0}: quelqu'un d'autre est en train d'écrire et votre tour n'est pas encore venu. Patientez un instant, relisez, puis réessayez",
    ),
    (
        "Cannot save: someone else rewrote the project between reading and writing (revision {from} → {to}, {by}). Read the current state again (status, board placement and so on) and retry",
        "Enregistrement impossible\u{a0}: quelqu'un d'autre a modifié le projet entre la lecture et l'écriture (révision {from} → {to}, {by}). Relisez l'état actuel (status, board placement, etc.) puis réessayez",
    ),
    ("Saved to {path}", "Enregistré dans {path}"),
    (
        "Cannot save: {why}",
        "Enregistrement impossible\u{a0}: {why}",
    ),
    ("Save as", "Enregistrer sous"),
    (
        "A project is created as a folder. A relative name is a path from where the program was started.",
        "Un projet est créé sous forme de dossier. Un nom relatif est un chemin à partir de l'endroit où le programme a été lancé.",
    ),
    ("Save", "Enregistrer"),
    ("Cancel", "Annuler"),
    ("Cancelled saving", "Enregistrement annulé"),
    (
        "Choose where to save the project (a .cwft folder is created)",
        "Choisissez où enregistrer le projet (un dossier .cwft est créé)",
    ),
    (
        "Cannot copy the project to {path}: {why}",
        "Impossible de copier le projet vers {path} : {why}",
    ),
    (
        "Choose a project (a .cwft folder) — unsaved changes will be discarded",
        "Choisir un projet (un dossier .cwft) — les modifications non enregistrées seront perdues",
    ),
    (
        "Choose a project (a .cwft folder)",
        "Choisir un projet (un dossier .cwft)",
    ),
    ("Cancelled opening", "Ouverture annulée"),
    (
        "{name} is not a Copperweft project",
        "{name} n'est pas un projet Copperweft",
    ),
    ("Start a new board", "Commencer une nouvelle carte"),
    (
        "There are unsaved changes. Discard them and start a new board?",
        "Des modifications ne sont pas enregistrées. Les abandonner et commencer une nouvelle carte\u{a0}?",
    ),
    ("Discard and start", "Abandonner et commencer"),
    (
        "Components on the schematic cannot be deleted here. Remove them on the schematic page: {references}",
        "Les composants du schéma ne peuvent pas être supprimés ici. Retirez-les sur la page du schéma\u{a0}: {references}",
    ),
    (
        "There are unsaved changes. Save them before closing?",
        "Des modifications ne sont pas enregistrées. Les enregistrer avant de fermer\u{a0}?",
    ),
    ("Save and close", "Enregistrer et fermer"),
    ("Discard and close", "Abandonner et fermer"),
    ("This cannot be undone.", "Cette action est irréversible."),
    ("Discard and revert", "Abandonner et revenir"),
    ("{reference} is marked DNP", "{reference} est marqué DNP"),
    (
        "{reference} is no longer marked DNP",
        "{reference} n'est plus marqué DNP",
    ),
    (
        "The Del key does not delete components. Use the delete button",
        "La touche Del ne supprime pas les composants. Utilisez le bouton de suppression",
    ),
    ("Open a project", "Ouvrir un projet"),
    (
        "Enter the path to the project folder (.cwft). A relative path starts from where the program was started.",
        "Indiquez le chemin du dossier du projet (.cwft). Un chemin relatif part de l'endroit où le programme a été lancé.",
    ),
    (
        "Unsaved changes will be discarded",
        "Les modifications non enregistrées seront perdues",
    ),
    ("Open", "Ouvrir"),
    (
        "The name to save under is empty",
        "Le nom d'enregistrement est vide",
    ),
    (
        "{path} already exists and is not a Copperweft project. Use another name",
        "{path} existe déjà et n'est pas un projet Copperweft. Choisissez un autre nom",
    ),
    ("Clearance", "Isolation"),
    ("Keepout", "Zone interdite"),
    ("Board edge", "Bord de la carte"),
    (
        "Fab minimum track width",
        "Largeur de piste minimale du fabricant",
    ),
    ("Fab minimum clearance", "Isolement minimal du fabricant"),
    (
        "{label} violations: {count}",
        "Violations ({label})\u{a0}: {count}",
    ),
    ("No board outline", "Contour de la carte manquant"),
    (
        "{violations}. Fix them before exporting",
        "{violations}. Corrigez-les avant d'exporter",
    ),
    (", ", ","),
    (
        "Wrote {count} files to {dir}",
        "Fichiers écrits dans {dir}\u{a0}: {count}",
    ),
    (
        "Cannot export: {why}",
        "Exportation impossible\u{a0}: {why}",
    ),
    (
        "Choose the folder for the fabrication files (it is created if it does not exist)",
        "Choisissez le dossier des fichiers de fabrication (il est créé s'il n'existe pas)",
    ),
    ("Cancelled exporting", "Export annulé"),
    (
        "{path} is a file, not a folder",
        "{path} est un fichier, pas un dossier",
    ),
    (
        "Enter the board outline's width and height in mm",
        "Indiquez la largeur et la hauteur du contour de la carte en mm",
    ),
    (
        "The board outline's width and height must be greater than 0",
        "La largeur et la hauteur du contour de la carte doivent être supérieures à 0",
    ),
    (
        "Set the board outline to {width} × {height} mm",
        "Contour de la carte défini à {width} × {height} mm",
    ),
    (
        "L{layer}  Tracks {tracks}",
        "L{layer}  Pistes\u{a0}: {tracks}",
    ),
    (" / Zones {nets}", " / Zones\u{a0}: {nets}"),
    ("No net is selected", "Aucun net n'est sélectionné"),
    (
        "Set {net} to \"{role}\"",
        "{net} défini comme «\u{a0}{role}\u{a0}»",
    ),
    (
        "No component is selected",
        "Aucun composant n'est sélectionné",
    ),
    ("Nothing changed", "Rien n'a changé"),
    (
        "Set value \"{value}\" and part number \"{mpn}\"",
        "Valeur «\u{a0}{value}\u{a0}» et référence fabricant «\u{a0}{mpn}\u{a0}» définies",
    ),
    (
        "Select 2 nets to make a pair that may be joined",
        "Sélectionnez 2 nets pour en faire une paire pouvant être reliée",
    ),
    (
        "A net cannot be tied to itself",
        "Un net ne peut pas être relié à lui-même",
    ),
    (
        "{a} and {b} are already a pair that may be joined",
        "{a} et {b} forment déjà une paire pouvant être reliée",
    ),
    (
        "Made {a} and {b} a pair that may be joined",
        "{a} et {b} forment désormais une paire pouvant être reliée",
    ),
    (
        "Placed {reference}. Drag to move it",
        "{reference} placé. Faites-le glisser pour le déplacer",
    ),
    (
        "Deleted {count} objects (Ctrl+Z brings them back)",
        "Objets supprimés\u{a0}: {count} (Ctrl+Z pour les rétablir)",
    ),
    (
        "Refilled {filled} zones",
        "Zones remplies à nouveau\u{a0}: {filled}",
    ),
    ("Cancelled", "Annulé"),
    (
        "Box-selected: {count} objects",
        "Objets sélectionnés par cadre\u{a0}: {count}",
    ),
    ("Schematic", "Schéma"),
    ("Layout", "Implantation"),
    ("Unrouted {count}", "Non routés\u{a0}: {count}"),
    (
        "Press X to switch. The selected component stays selected on the other page",
        "Appuyez sur X pour basculer. Le composant sélectionné le reste sur l'autre page",
    ),
    ("Page: {page}", "Page\u{a0}: {page}"),
    (
        "There is no schematic yet. Give an instruction in \"AI\" below, or add parts from the \"Components\" tab",
        "Il n'y a pas encore de schéma. Donnez une instruction depuis «\u{a0}IA\u{a0}» en bas, ou ajoutez des composants depuis l'onglet «\u{a0}Composants\u{a0}»",
    ),
    (
        "Moved {reference} (automatic rearrangement will not move it)",
        "{reference} déplacé (le réarrangement automatique ne le déplacera pas)",
    ),
    (
        "Editing is locked while the AI is working",
        "L'édition est verrouillée pendant que l'IA travaille",
    ),
    (
        "Net {net} ({pins} pins)",
        "Net {net} (broches\u{a0}: {pins})",
    ),
    (
        "Wire: press the pin to connect · S returns to select",
        "Fil\u{a0}: cliquez sur la broche à connecter · S revient à la sélection",
    ),
    (
        "Press the pin to connect to · Esc / right click cancels",
        "Cliquez sur la broche de destination · Esc / clic droit pour annuler",
    ),
    (
        "Click to select · Drag to move a component · R rotates · Del removes · W wires · Right drag pans the view",
        "Clic pour sélectionner · Glisser pour déplacer un composant · R pivote · Del retire · W trace un fil · Glisser droit pour déplacer la vue",
    ),
    (
        "AI is working — editing is locked (looking and zooming still work)",
        "L'IA travaille — l'édition est verrouillée (la consultation et le zoom restent possibles)",
    ),
    (
        "The project was rewritten elsewhere ({by}). Saving will overwrite it with what is here",
        "Le projet a été modifié ailleurs ({by}). L'enregistrement l'écrasera avec le contenu présent ici",
    ),
    ("Loaded: {by}", "Chargé\u{a0}: {by}"),
    (
        "Editing is locked while the AI is working. The last action was undone",
        "L'édition est verrouillée pendant que l'IA travaille. La dernière action a été annulée",
    ),
    ("Chip 0402", "Chip 0402"),
    ("Chip 0603", "Chip 0603"),
    ("Chip 0805", "Chip 0805"),
    ("Chip 1206", "Chip 1206"),
    ("Pin header 1x4", "Barrette 1x4"),
    ("Language", "Langue"),
    ("Language: {name}", "Langue\u{a0}: {name}"),
    // The 3D preview (`view3d.rs`)
    ("3D", "3D"),
    (
        "The board as it will be made: solder mask, silkscreen and component bodies. Nothing can be edited here",
        "La carte telle qu'elle sera fabriquée : vernis épargne, sérigraphie et corps des composants. Rien ne peut être modifié ici",
    ),
    (
        "Draw the board outline on the layout page to see the board in 3D",
        "Tracez le contour de la carte sur la page « Implantation » pour voir la carte en 3D",
    ),
    ("Top", "Dessus"),
    (
        "Look at the top of the board, straight on",
        "Regarder le dessus de la carte, de face",
    ),
    ("Bottom", "Dessous"),
    (
        "Look at the bottom of the board, turned over top to bottom",
        "Regarder le dessous de la carte, retournée de haut en bas",
    ),
    ("Whole board", "Carte entière"),
    (
        "Bring the whole board back into view (F, or double-click)",
        "Ramener toute la carte dans la vue (F, ou double-clic)",
    ),
    (
        "Parts are drawn from the 3D models their footprints refer to",
        "Les composants sont dessinés d'après les modèles 3D auxquels renvoient leurs empreintes",
    ),
    (
        "{count} parts have no 3D model to show: their bodies are sized from the pads",
        "{count} composants n'ont pas de modèle 3D à afficher : leurs corps sont dimensionnés d'après les pastilles",
    ),
    ("Unplaced {count}", "Non placés\u{a0}: {count}"),
    (
        "Components not placed yet: still piled at the origin, or outside the board outline",
        "Composants pas encore placés : toujours empilés à l'origine, ou hors du contour de la carte",
    ),
    (
        "Component bodies are approximate: sized from the pads, not from the parts",
        "Les corps des composants sont approximatifs : dimensionnés d'après les pastilles, pas d'après les pièces",
    ),
    (
        "Drag to turn the board · right-drag to move it · scroll to zoom",
        "Glisser pour tourner la carte · glisser avec le bouton droit pour la déplacer · molette pour zoomer",
    ),
];
