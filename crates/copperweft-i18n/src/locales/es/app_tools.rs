//! Spanish for the autoroute proposal and the schematic editor.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    ("The board is empty", "La placa está vacía"),
    ("Autoroute", "Autoenrutar"),
    ("Select", "Seleccionar"),
    ("Wire", "Cablear"),
    ("not connected to anything", "sin conexión"),
    ("{pin} ({name}) — {net}", "{pin} ({name}) — {net}"),
    (
        "Editing is not possible while the AI is working",
        "No se puede editar mientras la IA trabaja",
    ),
    ("Cannot change: {why}", "No se puede cambiar: {why}"),
    (
        ". Connected (labels with the same name), but no wire is drawn: {why}",
        ". Conectado (etiquetas con el mismo nombre), pero no se dibuja ningún cable: {why}",
    ),
    (
        "That is the same pin. Click a different pin",
        "Es el mismo pin. Haga clic en otro pin",
    ),
    ("Connect {from} and {to}", "Conectar {from} y {to}"),
    ("Already connected ({name})", "Ya están conectados ({name})"),
    (
        "Connected {from} and {to} (new net {name}){note}",
        "Se conectaron {from} y {to} (red nueva {name}){note}",
    ),
    (
        "Connected {pin} to {name}{note}",
        "Se conectó {pin} a {name}{note}",
    ),
    (
        "Cannot merge {keep} and {gone}: both have tracks you routed, or zones, on the board. Remove one of them on the layout page first",
        "No se pueden fusionar {keep} y {gone}: ambas tienen en la placa pistas enrutadas a mano o zonas. Quite antes una de ellas en la página de la placa",
    ),
    (
        "Merged {gone} into {keep} (Ctrl+Z if that is wrong){note}",
        "Se fusionó {gone} en {keep} (Ctrl+Z si no es correcto){note}",
    ),
    (
        "{pin} is not connected to anything",
        "{pin} no está conectado a nada",
    ),
    (
        "Disconnect {pin} from {name}",
        "Desconectar {pin} de {name}",
    ),
    (
        "Disconnected {pin} from {name}",
        "Se desconectó {pin} de {name}",
    ),
    (
        "Remove {references} from the circuit",
        "Quitar {references} del circuito",
    ),
    (
        "Removed {references} from the circuit (also gone from the board; Ctrl+Z if that is wrong)",
        "Se quitó {references} del circuito (también desaparece de la placa; Ctrl+Z si no es correcto)",
    ),
    ("The value is unchanged", "El valor no ha cambiado"),
    (
        "Set the value of {reference} to {value}",
        "Fijar el valor de {reference} en {value}",
    ),
    (
        "Changed the value of {reference} to {value}",
        "El valor de {reference} cambió a {value}",
    ),
    (
        "Save under a name first (the library is kept beside the project)",
        "Primero guarde con un nombre (la biblioteca se guarda junto al proyecto)",
    ),
    ("Library {path}: {why}", "Biblioteca {path}: {why}"),
    (
        "Part {mpn} is not in the library",
        "El componente {mpn} no está en la biblioteca",
    ),
    (
        "Add {reference} ({mpn}) to the circuit",
        "Añadir {reference} ({mpn}) al circuito",
    ),
    (
        "Added {reference} ({mpn}). Connect its pins with the wire tool (W)",
        "Se añadió {reference} ({mpn}). Conecte sus pines con la herramienta de cableado (W)",
    ),
    ("Undid: moving {reference}", "Deshecho: mover {reference}"),
    ("Nothing to undo", "No hay nada que deshacer"),
    ("Undid: {label}", "Deshecho: {label}"),
    ("Redid: moving {reference}", "Rehecho: mover {reference}"),
    ("Nothing to redo", "No hay nada que rehacer"),
    ("Redid: {label}", "Rehecho: {label}"),
    (
        "Nothing is selected to delete (click a component or a pin)",
        "No hay nada seleccionado para eliminar (haga clic en un componente o en un pin)",
    ),
    (
        "Select: click a component to select it, drag to move it. Click a pin to see what it connects to",
        "Seleccionar: clic en un componente para seleccionarlo, arrastrar para moverlo. Clic en un pin para ver a qué se conecta",
    ),
    (
        "Wire: click the two pins to connect, one after the other (Esc to cancel)",
        "Cablear: haga clic, uno tras otro, en los dos pines que se van a conectar (Esc para cancelar)",
    ),
    (
        "From {pin}. Click the pin to connect it to (Esc to cancel)",
        "Desde {pin}. Haga clic en el pin de destino (Esc para cancelar)",
    ),
    (
        "Cancelled. Click on a pin",
        "Cancelado. Haga clic sobre un pin",
    ),
    (
        "Click on a pin (a pin is the short line coming out of a component)",
        "Haga clic sobre un pin (un pin es la línea corta que sale de un componente)",
    ),
    ("Pin {pin}", "Pin {pin}"),
    ("Disconnect from net", "Desconectar de la red"),
    (
        "Disconnect this pin from the net it is connected to (Del)",
        "Desconectar este pin de la red a la que está conectado (Del)",
    ),
    (
        "To connect it, click this pin and the pin to connect it to with the wire tool (W).",
        "Para conectarlo, haga clic en este pin y en el pin de destino con la herramienta de cableado (W).",
    ),
    (
        "{others} more selected. The one shown is the first.",
        "Hay {others} más en la selección. Se muestra el primero.",
    ),
    ("{role} · {count} pins", "{role} · pines: {count}"),
    ("Net {name}", "Red {name}"),
    (
        "Change its role in the \"Nets\" tab.",
        "Su rol se cambia en la pestaña «Redes».",
    ),
    ("Nothing selected", "Nada seleccionado"),
    (
        "Click a component to change its value, or a pin to see what it connects to. Connect with the wire tool (W); add components in the \"Components\" tab. Anything about the schematic as a whole is in the \"Overview\" tab.",
        "Haga clic en un componente para cambiar su valor o en un pin para ver a qué se conecta. Conecte con la herramienta de cableado (W); añada componentes en la pestaña «Componentes». Lo relativo al esquema en conjunto está en la pestaña «General».",
    ),
    ("What the circuit contains", "Contenido del circuito"),
    ("Components", "Componentes"),
    ("Nets", "Redes"),
    ("On the schematic", "En el esquema"),
    ("Arrangement", "Disposición"),
    (
        "Arranged automatically by functional block. Components you have moved stay where they are.",
        "Se dispone automáticamente por bloques funcionales. Los componentes movidos a mano se quedan donde están.",
    ),
    ("Rearrange the schematic", "Reorganizar el esquema"),
    (
        "Rearrange automatically. Components you have moved stay where they are",
        "Reorganizar automáticamente. Los componentes movidos a mano se quedan donde están",
    ),
    ("Rearranged the schematic", "Se reorganizó el esquema"),
    ("Component {reference}", "Componente {reference}"),
    ("Value (e.g. 100nF)", "Valor (p. ej., 100nF)"),
    ("Change value", "Cambiar valor"),
    ("Remove from circuit", "Quitar del circuito"),
    (
        "Remove this component from the circuit. It is removed from the board too (Del)",
        "Quitar este componente del circuito. También se quita de la placa (Del)",
    ),
    ("Pins and connections", "Pines y conexiones"),
    ("{count} pins", "Pines: {count}"),
    (
        "Add to the circuit from the library",
        "Añadir al circuito desde la biblioteca",
    ),
    ("{count} parts", "Componentes: {count}"),
    (
        "Filter by part number or description",
        "Filtrar por número de pieza o descripción",
    ),
    ("Reload", "Recargar"),
    (
        "Reload the library (library/ beside the project)",
        "Recargar la biblioteca (library/ junto al proyecto)",
    ),
    (
        "The library has no parts. Add some with \"Import a KiCad part\" below, or ask the AI.",
        "La biblioteca no tiene componentes. Añada alguno con «Importar un componente de KiCad», más abajo, o pídaselo a la IA.",
    ),
    ("No part matches.", "Ningún componente coincide."),
    ("Add to the schematic", "Añadir al esquema"),
    (
        "Select a part from the list above",
        "Seleccione un componente de la lista de arriba",
    ),
    (
        "Placed at the centre of the view. Then drag it into place and connect its pins with the wire tool",
        "Se coloca en el centro de la vista. Después arrástrelo a su sitio y conecte sus pines con la herramienta de cableado",
    ),
];
