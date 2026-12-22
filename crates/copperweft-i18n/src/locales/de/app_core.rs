//! German for the application's core files.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    ("{path} does not exist", "{path} existiert nicht"),
    ("Opened the demo board", "Demo-Platine geöffnet"),
    ("Opened {path}", "{path} geöffnet"),
    (
        "{status} ({count} footprints differ from the library)",
        "{status} (vom Bibliotheksstand abweichende Footprints: {count})",
    ),
    ("Could not open {path}", "{path} kann nicht geöffnet werden"),
    (
        "{path} is not a Copperweft project. Starting with an empty board",
        "{path} ist kein Copperweft-Projekt. Es wird mit einer leeren Platine begonnen",
    ),
    (
        "Creating a new project at {path}",
        "Neues Projekt wird unter {path} angelegt",
    ),
    ("New board", "Neue Platine"),
    (
        "Nothing to route ({failed} could not be routed)",
        "Nichts zu routen (nicht routbar: {failed})",
    ),
    (
        "Proposal: {count} changes",
        "Vorschlag: {count} Änderung(en)",
    ),
    ("Cannot route: {why}", "Routen nicht möglich: {why}"),
    (
        "the routing grid's pitch is zero or negative",
        "das Raster des Routing-Gitters ist null oder negativ",
    ),
    (
        "there is no area or no layer to route on",
        "es gibt keine Fläche oder Lage zum Routen",
    ),
    (
        "the routing grid is too large ({nodes} cells); use a coarser pitch",
        "das Routing-Gitter ist zu groß ({nodes} Zellen); ein gröberes Raster verwenden",
    ),
    (
        "Accepted {count} changes",
        "Übernommene Änderungen: {count}",
    ),
    (
        "Accepted {count} changes (refilled {filled} zones)",
        "Übernommene Änderungen: {count} (neu gefüllte Zonen: {filled})",
    ),
    ("Cannot accept: {why}", "Übernehmen nicht möglich: {why}"),
    ("No symbol", "Kein Symbol"),
    (
        "Enter where the symbols are (the place that holds `.kicad_sym`)",
        "Ablageort der Symbole eingeben (der Ordner mit den `.kicad_sym`-Dateien)",
    ),
    (
        "No `.kicad_sym` in {path}",
        "Keine `.kicad_sym`-Datei in {path}",
    ),
    (
        "{path} had no symbol matching this board's part numbers",
        "In {path} gab es kein Symbol, das zu den Teilenummern dieser Platine passt",
    ),
    ("Imported {count} symbols", "Importierte Symbole: {count}"),
    (
        "Cannot run ERC without symbols. Import them first",
        "Ohne Symbole kann ERC nicht ausgeführt werden. Zuerst Symbole importieren",
    ),
    (
        "ERC: {errors} errors / {warnings} warnings ({checked} nets decided, {skipped} undecided)",
        "ERC: Fehler {errors} / Warnungen {warnings} (Netze bewertet: {checked}, nicht bewertet: {skipped})",
    ),
    (
        "DRC could not run to the end",
        "DRC konnte nicht bis zum Ende ausgeführt werden",
    ),
    ("Enter a name to save under", "Namen zum Speichern eingeben"),
    (
        "Cannot save: someone else is writing and the turn to write has not come. Wait a little, read again, and retry",
        "Speichern nicht möglich: Jemand anderes schreibt gerade, und der Schreibzugriff ist noch nicht frei. Kurz warten, neu einlesen und erneut versuchen",
    ),
    (
        "Cannot save: someone else rewrote the project between reading and writing (revision {from} → {to}, {by}). Read the current state again (status, board placement and so on) and retry",
        "Speichern nicht möglich: Zwischen Lesen und Schreiben hat jemand anderes das Projekt geändert (Revision {from} → {to}, {by}). Den aktuellen Stand neu einlesen (status, board placement usw.) und erneut versuchen",
    ),
    ("Saved to {path}", "Gespeichert unter {path}"),
    ("Cannot save: {why}", "Speichern nicht möglich: {why}"),
    ("Save as", "Speichern unter"),
    (
        "A project is created as a folder. A relative name is a path from where the program was started.",
        "Ein Projekt wird als Ordner angelegt. Ein relativer Name ist ein Pfad ab dem Verzeichnis, in dem das Programm gestartet wurde.",
    ),
    ("Save", "Speichern"),
    ("Cancel", "Abbrechen"),
    ("Cancelled saving", "Speichern abgebrochen"),
    (
        "Choose where to save the project (a .cwft folder is created)",
        "Speicherort des Projekts wählen (ein .cwft-Ordner wird angelegt)",
    ),
    (
        "Cannot copy the project to {path}: {why}",
        "Das Projekt kann nicht nach {path} kopiert werden: {why}",
    ),
    (
        "Choose a project (a .cwft folder) — unsaved changes will be discarded",
        "Projekt wählen (ein .cwft-Ordner) – nicht gespeicherte Änderungen werden verworfen",
    ),
    (
        "Choose a project (a .cwft folder)",
        "Projekt wählen (ein .cwft-Ordner)",
    ),
    ("Cancelled opening", "Öffnen abgebrochen"),
    (
        "{name} is not a Copperweft project",
        "{name} ist kein Copperweft-Projekt",
    ),
    ("Start a new board", "Neue Platine beginnen"),
    (
        "There are unsaved changes. Discard them and start a new board?",
        "Es gibt nicht gespeicherte Änderungen. Verwerfen und eine neue Platine beginnen?",
    ),
    ("Discard and start", "Verwerfen und beginnen"),
    (
        "Components on the schematic cannot be deleted here. Remove them on the schematic page: {references}",
        "Bauteile im Schaltplan können hier nicht gelöscht werden. Entfernen Sie sie auf der Schaltplanseite: {references}",
    ),
    (
        "There are unsaved changes. Save them before closing?",
        "Es gibt nicht gespeicherte Änderungen. Vor dem Schließen speichern?",
    ),
    ("Save and close", "Speichern und schließen"),
    ("Discard and close", "Verwerfen und schließen"),
    (
        "This cannot be undone.",
        "Dies kann nicht rückgängig gemacht werden.",
    ),
    ("Discard and revert", "Verwerfen und zurücksetzen"),
    (
        "{reference} is marked DNP",
        "{reference} ist als DNP markiert",
    ),
    (
        "{reference} is no longer marked DNP",
        "{reference} ist nicht mehr als DNP markiert",
    ),
    (
        "The Del key does not delete components. Use the delete button",
        "Die Del-Taste löscht keine Bauteile. Verwenden Sie die Löschen-Schaltfläche",
    ),
    ("Open a project", "Projekt öffnen"),
    (
        "Enter the path to the project folder (.cwft). A relative path starts from where the program was started.",
        "Pfad zum Projektordner (.cwft) eingeben. Ein relativer Pfad gilt ab dem Verzeichnis, in dem das Programm gestartet wurde.",
    ),
    (
        "Unsaved changes will be discarded",
        "Nicht gespeicherte Änderungen werden verworfen",
    ),
    ("Open", "Öffnen"),
    (
        "The name to save under is empty",
        "Der Name zum Speichern ist leer",
    ),
    (
        "{path} already exists and is not a Copperweft project. Use another name",
        "{path} existiert bereits und ist kein Copperweft-Projekt. Einen anderen Namen verwenden",
    ),
    ("Clearance", "Abstand"),
    ("Keepout", "Sperrfläche"),
    ("Board edge", "Platinenrand"),
    (
        "Fab minimum track width",
        "Mindestleiterbahnbreite des Fertigers",
    ),
    ("Fab minimum clearance", "Mindestabstand des Fertigers"),
    ("{label} violations: {count}", "Verstöße ({label}): {count}"),
    ("No board outline", "Kein Platinenumriss"),
    (
        "{violations}. Fix them before exporting",
        "{violations}. Vor dem Export beheben",
    ),
    (", ", ","),
    (
        "Wrote {count} files to {dir}",
        "Dateien nach {dir} geschrieben: {count}",
    ),
    ("Cannot export: {why}", "Export nicht möglich: {why}"),
    (
        "Choose the folder for the fabrication files (it is created if it does not exist)",
        "Ordner für die Fertigungsdaten wählen (wird angelegt, falls er nicht existiert)",
    ),
    ("Cancelled exporting", "Export abgebrochen"),
    (
        "{path} is a file, not a folder",
        "{path} ist eine Datei, kein Ordner",
    ),
    (
        "Enter the board outline's width and height in mm",
        "Breite und Höhe des Platinenumrisses in mm eingeben",
    ),
    (
        "The board outline's width and height must be greater than 0",
        "Breite und Höhe des Platinenumrisses müssen größer als 0 sein",
    ),
    (
        "Set the board outline to {width} × {height} mm",
        "Platinenumriss auf {width} × {height} mm gesetzt",
    ),
    (
        "L{layer}  Tracks {tracks}",
        "L{layer}  Leiterbahnen {tracks}",
    ),
    (" / Zones {nets}", " / Zonen {nets}"),
    ("No net is selected", "Kein Netz ausgewählt"),
    ("Set {net} to \"{role}\"", "{net} auf „{role}“ gesetzt"),
    ("No component is selected", "Kein Bauteil ausgewählt"),
    ("Nothing changed", "Nichts geändert"),
    (
        "Set value \"{value}\" and part number \"{mpn}\"",
        "Wert „{value}“ und Teilenummer „{mpn}“ gesetzt",
    ),
    (
        "Select 2 nets to make a pair that may be joined",
        "2 Netze auswählen, um ein Paar zu bilden, das verbunden sein darf",
    ),
    (
        "A net cannot be tied to itself",
        "Ein Netz kann nicht mit sich selbst verbunden werden",
    ),
    (
        "{a} and {b} are already a pair that may be joined",
        "{a} und {b} sind bereits ein Paar, das verbunden sein darf",
    ),
    (
        "Made {a} and {b} a pair that may be joined",
        "{a} und {b} dürfen jetzt verbunden sein",
    ),
    (
        "Placed {reference}. Drag to move it",
        "{reference} platziert. Zum Verschieben ziehen",
    ),
    (
        "Deleted {count} objects (Ctrl+Z brings them back)",
        "Gelöschte Objekte: {count} (Ctrl+Z stellt sie wieder her)",
    ),
    ("Refilled {filled} zones", "Neu gefüllte Zonen: {filled}"),
    ("Cancelled", "Abgebrochen"),
    (
        "Box-selected: {count} objects",
        "Mit Rahmen ausgewählte Objekte: {count}",
    ),
    ("Schematic", "Schaltplan"),
    ("Layout", "Layout"),
    ("Unrouted {count}", "Ungeroutet {count}"),
    (
        "Press X to switch. The selected component stays selected on the other page",
        "Mit X wechseln. Das ausgewählte Bauteil bleibt in der anderen Ansicht ausgewählt",
    ),
    ("Page: {page}", "Ansicht: {page}"),
    (
        "There is no schematic yet. Give an instruction in \"AI\" below, or add parts from the \"Components\" tab",
        "Es gibt noch keinen Schaltplan. Unten unter „KI“ eine Anweisung geben oder im Tab „Bauteile“ Bauteile hinzufügen",
    ),
    (
        "Moved {reference} (automatic rearrangement will not move it)",
        "{reference} verschoben (die automatische Neuanordnung verschiebt es nicht mehr)",
    ),
    (
        "Editing is locked while the AI is working",
        "Während die KI arbeitet, ist die Bearbeitung gesperrt",
    ),
    ("Net {net} ({pins} pins)", "Netz {net} (Pins: {pins})"),
    (
        "Wire: press the pin to connect · S returns to select",
        "Verbinden: den zu verbindenden Pin anklicken · S kehrt zur Auswahl zurück",
    ),
    (
        "Press the pin to connect to · Esc / right click cancels",
        "Den Ziel-Pin anklicken · Esc / Rechtsklick bricht ab",
    ),
    (
        "Click to select · Drag to move a component · R rotates · Del removes · W wires · Right drag pans the view",
        "Klicken wählt aus · Ziehen verschiebt ein Bauteil · R dreht · Del entfernt · W verbindet · Rechts ziehen verschiebt die Ansicht",
    ),
    (
        "AI is working — editing is locked (looking and zooming still work)",
        "KI arbeitet – Bearbeitung gesperrt (Ansehen und Zoomen sind weiter möglich)",
    ),
    (
        "The project was rewritten elsewhere ({by}). Saving will overwrite it with what is here",
        "Das Projekt wurde an anderer Stelle geändert ({by}). Beim Speichern wird es mit dem hiesigen Stand überschrieben",
    ),
    ("Loaded: {by}", "Geladen: {by}"),
    (
        "Editing is locked while the AI is working. The last action was undone",
        "Während die KI arbeitet, ist die Bearbeitung gesperrt. Die letzte Aktion wurde rückgängig gemacht",
    ),
    ("Chip 0402", "Chip 0402"),
    ("Chip 0603", "Chip 0603"),
    ("Chip 0805", "Chip 0805"),
    ("Chip 1206", "Chip 1206"),
    ("Pin header 1x4", "Stiftleiste 1x4"),
    ("Language", "Sprache"),
    ("Language: {name}", "Sprache: {name}"),
    // The 3D preview (`view3d.rs`)
    ("3D", "3D"),
    (
        "The board as it will be made: solder mask, silkscreen and component bodies. Nothing can be edited here",
        "Die Platine, wie sie gefertigt wird: Lötstopplack, Bestückungsdruck und Bauteilkörper. Hier lässt sich nichts bearbeiten",
    ),
    (
        "Draw the board outline on the layout page to see the board in 3D",
        "Zeichnen Sie den Platinenumriss auf der Layout-Seite, um die Platine in 3D zu sehen",
    ),
    ("Top", "Oben"),
    (
        "Look at the top of the board, straight on",
        "Die Oberseite der Platine von vorn ansehen",
    ),
    ("Bottom", "Unten"),
    (
        "Look at the bottom of the board, turned over top to bottom",
        "Die Unterseite der Platine ansehen, von oben nach unten gewendet",
    ),
    ("Whole board", "Ganze Platine"),
    (
        "Bring the whole board back into view (F, or double-click)",
        "Die ganze Platine wieder ins Bild holen (F oder Doppelklick)",
    ),
    (
        "Parts are drawn from the 3D models their footprints refer to",
        "Bauteile werden nach den 3D-Modellen gezeichnet, auf die ihre Footprints verweisen",
    ),
    (
        "{count} parts have no 3D model to show: their bodies are sized from the pads",
        "{count} Bauteile haben kein darstellbares 3D-Modell: ihre Körper sind aus den Pads bemessen",
    ),
    ("Unplaced {count}", "Unplatziert {count}"),
    (
        "Components not placed yet: still piled at the origin, or outside the board outline",
        "Noch nicht platzierte Bauteile: liegen gestapelt am Ursprung oder außerhalb des Platinenumrisses",
    ),
    (
        "Component bodies are approximate: sized from the pads, not from the parts",
        "Bauteilkörper sind Näherungen: aus den Pads bemessen, nicht aus den Bauteilen",
    ),
    (
        "Drag to turn the board · right-drag to move it · scroll to zoom",
        "Ziehen dreht die Platine · Rechtsziehen verschiebt sie · Scrollen zoomt",
    ),
];
