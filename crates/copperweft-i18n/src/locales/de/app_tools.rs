//! German for the autoroute proposal and the schematic editor.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    ("The board is empty", "Die Platine ist leer"),
    ("Autoroute", "Autorouting"),
    ("Select", "Auswahl"),
    ("Wire", "Verbinden"),
    ("not connected to anything", "mit nichts verbunden"),
    ("{pin} ({name}) — {net}", "{pin} ({name}) – {net}"),
    (
        "Editing is not possible while the AI is working",
        "Während die KI arbeitet, ist keine Bearbeitung möglich",
    ),
    ("Cannot change: {why}", "Ändern nicht möglich: {why}"),
    (
        ". Connected (labels with the same name), but no wire is drawn: {why}",
        ". Verbunden (gleichnamige Labels), aber es wird keine Linie gezeichnet: {why}",
    ),
    (
        "That is the same pin. Click a different pin",
        "Das ist derselbe Pin. Einen anderen Pin anklicken",
    ),
    ("Connect {from} and {to}", "{from} und {to} verbinden"),
    ("Already connected ({name})", "Bereits verbunden ({name})"),
    (
        "Connected {from} and {to} (new net {name}){note}",
        "{from} und {to} verbunden (neues Netz {name}){note}",
    ),
    (
        "Connected {pin} to {name}{note}",
        "{pin} mit {name} verbunden{note}",
    ),
    (
        "Cannot merge {keep} and {gone}: both have tracks you routed, or zones, on the board. Remove one of them on the layout page first",
        "{keep} und {gone} können nicht zusammengeführt werden: Beide haben auf der Platine von Hand geroutete Leiterbahnen oder Zonen. Zuerst im Layout eines von beiden entfernen",
    ),
    (
        "Merged {gone} into {keep} (Ctrl+Z if that is wrong){note}",
        "{gone} mit {keep} zusammengeführt (falls falsch: Ctrl+Z){note}",
    ),
    (
        "{pin} is not connected to anything",
        "{pin} ist mit nichts verbunden",
    ),
    ("Disconnect {pin} from {name}", "{pin} von {name} trennen"),
    (
        "Disconnected {pin} from {name}",
        "{pin} von {name} getrennt",
    ),
    (
        "Remove {references} from the circuit",
        "{references} aus der Schaltung entfernen",
    ),
    (
        "Removed {references} from the circuit (also gone from the board; Ctrl+Z if that is wrong)",
        "{references} aus der Schaltung entfernt (auch von der Platine; falls falsch: Ctrl+Z)",
    ),
    ("The value is unchanged", "Der Wert ist unverändert"),
    (
        "Set the value of {reference} to {value}",
        "Wert von {reference} auf {value} setzen",
    ),
    (
        "Changed the value of {reference} to {value}",
        "Wert von {reference} auf {value} geändert",
    ),
    (
        "Save under a name first (the library is kept beside the project)",
        "Zuerst unter einem Namen speichern (die Bibliothek liegt neben dem Projekt)",
    ),
    ("Library {path}: {why}", "Bibliothek {path}: {why}"),
    (
        "Part {mpn} is not in the library",
        "Bauteil {mpn} ist nicht in der Bibliothek",
    ),
    (
        "Add {reference} ({mpn}) to the circuit",
        "{reference} ({mpn}) zur Schaltung hinzufügen",
    ),
    (
        "Added {reference} ({mpn}). Connect its pins with the wire tool (W)",
        "{reference} ({mpn}) hinzugefügt. Die Pins mit dem Verbindungswerkzeug (W) verbinden",
    ),
    (
        "Undid: moving {reference}",
        "Rückgängig gemacht: {reference} verschieben",
    ),
    ("Nothing to undo", "Nichts rückgängig zu machen"),
    ("Undid: {label}", "Rückgängig gemacht: {label}"),
    (
        "Redid: moving {reference}",
        "Wiederholt: {reference} verschieben",
    ),
    ("Nothing to redo", "Nichts zu wiederholen"),
    ("Redid: {label}", "Wiederholt: {label}"),
    (
        "Nothing is selected to delete (click a component or a pin)",
        "Nichts zum Löschen ausgewählt (ein Bauteil oder einen Pin anklicken)",
    ),
    (
        "Select: click a component to select it, drag to move it. Click a pin to see what it connects to",
        "Auswahl: Ein Bauteil anklicken, um es auszuwählen, und ziehen, um es zu verschieben. Einen Pin anklicken, um zu sehen, womit er verbunden ist",
    ),
    (
        "Wire: click the two pins to connect, one after the other (Esc to cancel)",
        "Verbinden: die beiden zu verbindenden Pins nacheinander anklicken (Esc bricht ab)",
    ),
    (
        "From {pin}. Click the pin to connect it to (Esc to cancel)",
        "Von {pin}. Den Ziel-Pin anklicken (Esc bricht ab)",
    ),
    (
        "Cancelled. Click on a pin",
        "Abgebrochen. Auf einen Pin klicken",
    ),
    (
        "Click on a pin (a pin is the short line coming out of a component)",
        "Auf einen Pin klicken (ein Pin ist die kurze Linie, die aus einem Bauteil herausragt)",
    ),
    ("Pin {pin}", "Pin {pin}"),
    ("Disconnect from net", "Vom Netz trennen"),
    (
        "Disconnect this pin from the net it is connected to (Del)",
        "Diesen Pin von seinem Netz trennen (Del)",
    ),
    (
        "To connect it, click this pin and the pin to connect it to with the wire tool (W).",
        "Zum Verbinden mit dem Verbindungswerkzeug (W) diesen Pin und den Ziel-Pin anklicken.",
    ),
    (
        "{others} more selected. The one shown is the first.",
        "{others} weitere ausgewählt. Angezeigt wird das erste Objekt.",
    ),
    ("{role} · {count} pins", "{role} · Pins: {count}"),
    ("Net {name}", "Netz {name}"),
    (
        "Change its role in the \"Nets\" tab.",
        "Die Rolle wird im Tab „Netze“ geändert.",
    ),
    ("Nothing selected", "Nichts ausgewählt"),
    (
        "Click a component to change its value, or a pin to see what it connects to. Connect with the wire tool (W); add components in the \"Components\" tab. Anything about the schematic as a whole is in the \"Overview\" tab.",
        "Ein Bauteil anklicken, um seinen Wert zu ändern, oder einen Pin, um zu sehen, womit er verbunden ist. Verbunden wird mit dem Verbindungswerkzeug (W); Bauteile werden im Tab „Bauteile“ hinzugefügt. Alles zum Schaltplan als Ganzem steht im Tab „Übersicht“.",
    ),
    ("What the circuit contains", "Inhalt der Schaltung"),
    ("Components", "Bauteile"),
    ("Nets", "Netze"),
    ("On the schematic", "Im Schaltplan"),
    ("Arrangement", "Anordnung"),
    (
        "Arranged automatically by functional block. Components you have moved stay where they are.",
        "Wird automatisch nach Funktionsblöcken angeordnet. Von Hand verschobene Bauteile bleiben an ihrem Platz.",
    ),
    ("Rearrange the schematic", "Schaltplan neu anordnen"),
    (
        "Rearrange automatically. Components you have moved stay where they are",
        "Automatisch neu anordnen. Von Hand verschobene Bauteile bleiben an ihrem Platz",
    ),
    ("Rearranged the schematic", "Schaltplan neu angeordnet"),
    ("Component {reference}", "Bauteil {reference}"),
    ("Value (e.g. 100nF)", "Wert (z. B. 100nF)"),
    ("Change value", "Wert ändern"),
    ("Remove from circuit", "Aus Schaltung entfernen"),
    (
        "Remove this component from the circuit. It is removed from the board too (Del)",
        "Dieses Bauteil aus der Schaltung entfernen. Es wird auch von der Platine entfernt (Del)",
    ),
    ("Pins and connections", "Pins und Verbindungen"),
    ("{count} pins", "Pins: {count}"),
    (
        "Add to the circuit from the library",
        "Aus der Bibliothek zur Schaltung hinzufügen",
    ),
    ("{count} parts", "Bauteile: {count}"),
    (
        "Filter by part number or description",
        "Nach Teilenummer oder Beschreibung filtern",
    ),
    ("Reload", "Neu laden"),
    (
        "Reload the library (library/ beside the project)",
        "Bibliothek neu laden (library/ neben dem Projekt)",
    ),
    (
        "The library has no parts. Add some with \"Import a KiCad part\" below, or ask the AI.",
        "Die Bibliothek enthält keine Bauteile. Unten mit „KiCad-Bauteil importieren“ welche hinzufügen oder die KI fragen.",
    ),
    ("No part matches.", "Kein passendes Bauteil."),
    ("Add to the schematic", "Zum Schaltplan hinzufügen"),
    (
        "Select a part from the list above",
        "Ein Bauteil aus der Liste oben wählen",
    ),
    (
        "Placed at the centre of the view. Then drag it into place and connect its pins with the wire tool",
        "Wird in der Mitte der Ansicht platziert. Danach an seinen Platz ziehen und die Pins mit dem Verbindungswerkzeug verbinden",
    ),
];
