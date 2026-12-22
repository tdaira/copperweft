//! Spanish for the application's core files.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    ("{path} does not exist", "{path} no existe"),
    ("Opened the demo board", "Se abrió la placa de demostración"),
    ("Opened {path}", "Se abrió {path}"),
    (
        "{status} ({count} footprints differ from the library)",
        "{status} (huellas que difieren de la biblioteca: {count})",
    ),
    ("Could not open {path}", "No se pudo abrir {path}"),
    (
        "{path} is not a Copperweft project. Starting with an empty board",
        "{path} no es un proyecto de Copperweft. Se empieza con una placa vacía",
    ),
    (
        "Creating a new project at {path}",
        "Se crea un proyecto nuevo en {path}",
    ),
    ("New board", "Placa nueva"),
    (
        "Nothing to route ({failed} could not be routed)",
        "Nada que enrutar (no enrutadas: {failed})",
    ),
    ("Proposal: {count} changes", "Cambios propuestos: {count}"),
    ("Cannot route: {why}", "No se puede enrutar: {why}"),
    (
        "the routing grid's pitch is zero or negative",
        "el paso de la rejilla de enrutado es cero o negativo",
    ),
    (
        "there is no area or no layer to route on",
        "no hay área o capa donde enrutar",
    ),
    (
        "the routing grid is too large ({nodes} cells); use a coarser pitch",
        "la rejilla de enrutado es demasiado grande ({nodes} celdas); use un paso más grueso",
    ),
    ("Accepted {count} changes", "Cambios aceptados: {count}"),
    (
        "Accepted {count} changes (refilled {filled} zones)",
        "Cambios aceptados: {count} (zonas rellenadas de nuevo: {filled})",
    ),
    ("Cannot accept: {why}", "No se puede aceptar: {why}"),
    ("No symbol", "Sin símbolo"),
    (
        "Enter where the symbols are (the place that holds `.kicad_sym`)",
        "Indique dónde están los símbolos (la ubicación que contiene los `.kicad_sym`)",
    ),
    (
        "No `.kicad_sym` in {path}",
        "No hay ningún `.kicad_sym` en {path}",
    ),
    (
        "{path} had no symbol matching this board's part numbers",
        "En {path} no había ningún símbolo que coincida con los números de pieza de esta placa",
    ),
    ("Imported {count} symbols", "Símbolos importados: {count}"),
    (
        "Cannot run ERC without symbols. Import them first",
        "No se puede ejecutar el ERC sin símbolos. Impórtelos primero",
    ),
    (
        "ERC: {errors} errors / {warnings} warnings ({checked} nets decided, {skipped} undecided)",
        "ERC: errores {errors} / advertencias {warnings} (redes evaluadas: {checked}; sin evaluar: {skipped})",
    ),
    (
        "DRC could not run to the end",
        "El DRC no pudo ejecutarse hasta el final",
    ),
    (
        "Enter a name to save under",
        "Indique un nombre con el que guardar",
    ),
    (
        "Cannot save: someone else is writing and the turn to write has not come. Wait a little, read again, and retry",
        "No se puede guardar: otro proceso está escribiendo y aún no ha llegado el turno de escritura. Espere un momento, vuelva a leer y reinténtelo",
    ),
    (
        "Cannot save: someone else rewrote the project between reading and writing (revision {from} → {to}, {by}). Read the current state again (status, board placement and so on) and retry",
        "No se puede guardar: otro proceso reescribió el proyecto entre la lectura y la escritura (revisión {from} → {to}, {by}). Vuelva a leer el estado actual (status, board placement, etc.) y reinténtelo",
    ),
    ("Saved to {path}", "Guardado en {path}"),
    ("Cannot save: {why}", "No se puede guardar: {why}"),
    ("Save as", "Guardar como"),
    (
        "A project is created as a folder. A relative name is a path from where the program was started.",
        "Un proyecto se crea como una carpeta. Un nombre relativo es una ruta desde donde se inició el programa.",
    ),
    ("Save", "Guardar"),
    ("Cancel", "Cancelar"),
    ("Cancelled saving", "Guardado cancelado"),
    (
        "Choose where to save the project (a .cwft folder is created)",
        "Elija dónde guardar el proyecto (se crea una carpeta .cwft)",
    ),
    (
        "Cannot copy the project to {path}: {why}",
        "No se puede copiar el proyecto a {path}: {why}",
    ),
    (
        "Choose a project (a .cwft folder) — unsaved changes will be discarded",
        "Elija un proyecto (una carpeta .cwft): los cambios sin guardar se descartarán",
    ),
    (
        "Choose a project (a .cwft folder)",
        "Elija un proyecto (una carpeta .cwft)",
    ),
    ("Cancelled opening", "Apertura cancelada"),
    (
        "{name} is not a Copperweft project",
        "{name} no es un proyecto de Copperweft",
    ),
    ("Start a new board", "Empezar una placa nueva"),
    (
        "There are unsaved changes. Discard them and start a new board?",
        "Hay cambios sin guardar. ¿Descartarlos y empezar una placa nueva?",
    ),
    ("Discard and start", "Descartar y empezar"),
    (
        "Components on the schematic cannot be deleted here. Remove them on the schematic page: {references}",
        "Los componentes del esquema no se pueden eliminar aquí. Quítelos en la página del esquema: {references}",
    ),
    (
        "There are unsaved changes. Save them before closing?",
        "Hay cambios sin guardar. ¿Guardarlos antes de cerrar?",
    ),
    ("Save and close", "Guardar y cerrar"),
    ("Discard and close", "Descartar y cerrar"),
    (
        "This cannot be undone.",
        "Esta acción no se puede deshacer.",
    ),
    ("Discard and revert", "Descartar y volver"),
    ("{reference} is marked DNP", "{reference} marcado como DNP"),
    (
        "{reference} is no longer marked DNP",
        "{reference} ya no está marcado como DNP",
    ),
    (
        "The Del key does not delete components. Use the delete button",
        "La tecla Del no elimina componentes. Use el botón de eliminar",
    ),
    ("Open a project", "Abrir un proyecto"),
    (
        "Enter the path to the project folder (.cwft). A relative path starts from where the program was started.",
        "Indique la ruta de la carpeta del proyecto (.cwft). Una ruta relativa parte de donde se inició el programa.",
    ),
    (
        "Unsaved changes will be discarded",
        "Los cambios sin guardar se descartarán",
    ),
    ("Open", "Abrir"),
    (
        "The name to save under is empty",
        "El nombre con el que guardar está vacío",
    ),
    (
        "{path} already exists and is not a Copperweft project. Use another name",
        "{path} ya existe y no es un proyecto de Copperweft. Use otro nombre",
    ),
    ("Clearance", "Margen"),
    ("Keepout", "Zona restringida"),
    ("Board edge", "Borde de la placa"),
    (
        "Fab minimum track width",
        "Ancho mínimo de pista del fabricante",
    ),
    ("Fab minimum clearance", "Separación mínima del fabricante"),
    (
        "{label} violations: {count}",
        "Infracciones ({label}): {count}",
    ),
    ("No board outline", "Falta el contorno de placa"),
    (
        "{violations}. Fix them before exporting",
        "{violations}. Corríjalas antes de exportar",
    ),
    (", ", ", "),
    (
        "Wrote {count} files to {dir}",
        "Archivos escritos en {dir}: {count}",
    ),
    ("Cannot export: {why}", "No se puede exportar: {why}"),
    (
        "Choose the folder for the fabrication files (it is created if it does not exist)",
        "Elija la carpeta para los archivos de fabricación (se crea si no existe)",
    ),
    ("Cancelled exporting", "Exportación cancelada"),
    (
        "{path} is a file, not a folder",
        "{path} es un archivo, no una carpeta",
    ),
    (
        "Enter the board outline's width and height in mm",
        "Indique la anchura y la altura del contorno de placa en mm",
    ),
    (
        "The board outline's width and height must be greater than 0",
        "La anchura y la altura del contorno de placa deben ser mayores que 0",
    ),
    (
        "Set the board outline to {width} × {height} mm",
        "Contorno de placa fijado en {width} × {height} mm",
    ),
    ("L{layer}  Tracks {tracks}", "L{layer}  Pistas {tracks}"),
    (" / Zones {nets}", " / Zonas {nets}"),
    ("No net is selected", "No hay ninguna red seleccionada"),
    ("Set {net} to \"{role}\"", "Se asignó «{role}» a {net}"),
    (
        "No component is selected",
        "No hay ningún componente seleccionado",
    ),
    ("Nothing changed", "Sin cambios"),
    (
        "Set value \"{value}\" and part number \"{mpn}\"",
        "Se asignaron el valor «{value}» y el número de pieza «{mpn}»",
    ),
    (
        "Select 2 nets to make a pair that may be joined",
        "Seleccione 2 redes para formar un par que puede unirse",
    ),
    (
        "A net cannot be tied to itself",
        "Una red no puede unirse consigo misma",
    ),
    (
        "{a} and {b} are already a pair that may be joined",
        "{a} y {b} ya son un par que puede unirse",
    ),
    (
        "Made {a} and {b} a pair that may be joined",
        "{a} y {b} forman ahora un par que puede unirse",
    ),
    (
        "Placed {reference}. Drag to move it",
        "Se colocó {reference}. Arrastre para moverlo",
    ),
    (
        "Deleted {count} objects (Ctrl+Z brings them back)",
        "Objetos eliminados: {count} (Ctrl+Z los recupera)",
    ),
    (
        "Refilled {filled} zones",
        "Zonas rellenadas de nuevo: {filled}",
    ),
    ("Cancelled", "Cancelado"),
    (
        "Box-selected: {count} objects",
        "Seleccionados por recuadro: {count}",
    ),
    ("Schematic", "Esquema"),
    ("Layout", "Placa"),
    ("Unrouted {count}", "Sin enrutar {count}"),
    (
        "Press X to switch. The selected component stays selected on the other page",
        "Pulse X para cambiar. El componente seleccionado sigue seleccionado en la otra página",
    ),
    ("Page: {page}", "Página: {page}"),
    (
        "There is no schematic yet. Give an instruction in \"AI\" below, or add parts from the \"Components\" tab",
        "Aún no hay esquema. Dé una instrucción desde «IA», abajo, o añada componentes desde la pestaña «Componentes»",
    ),
    (
        "Moved {reference} (automatic rearrangement will not move it)",
        "Se movió {reference} (la reorganización automática no lo moverá)",
    ),
    (
        "Editing is locked while the AI is working",
        "La edición está bloqueada mientras la IA trabaja",
    ),
    ("Net {net} ({pins} pins)", "Red {net} (pines: {pins})"),
    (
        "Wire: press the pin to connect · S returns to select",
        "Cablear: pulse el pin que se va a conectar · S vuelve a seleccionar",
    ),
    (
        "Press the pin to connect to · Esc / right click cancels",
        "Pulse el pin de destino · Esc / clic derecho cancela",
    ),
    (
        "Click to select · Drag to move a component · R rotates · Del removes · W wires · Right drag pans the view",
        "Clic para seleccionar · Arrastrar para mover un componente · R gira · Del quita · W cablea · Arrastrar con el botón derecho desplaza la vista",
    ),
    (
        "AI is working — editing is locked (looking and zooming still work)",
        "La IA está trabajando: la edición está bloqueada (se puede seguir mirando y ampliando)",
    ),
    (
        "The project was rewritten elsewhere ({by}). Saving will overwrite it with what is here",
        "El proyecto se reescribió en otro lugar ({by}). Al guardar se sobrescribirá con lo que hay aquí",
    ),
    ("Loaded: {by}", "Cargado: {by}"),
    (
        "Editing is locked while the AI is working. The last action was undone",
        "La edición está bloqueada mientras la IA trabaja. Se deshizo la última acción",
    ),
    ("Chip 0402", "Chip 0402"),
    ("Chip 0603", "Chip 0603"),
    ("Chip 0805", "Chip 0805"),
    ("Chip 1206", "Chip 1206"),
    ("Pin header 1x4", "Tira de pines 1x4"),
    ("Language", "Idioma"),
    ("Language: {name}", "Idioma: {name}"),
    // The 3D preview (`view3d.rs`)
    ("3D", "3D"),
    (
        "The board as it will be made: solder mask, silkscreen and component bodies. Nothing can be edited here",
        "La placa tal como se fabricará: máscara de soldadura, serigrafía y cuerpos de los componentes. Aquí no se puede editar nada",
    ),
    (
        "Draw the board outline on the layout page to see the board in 3D",
        "Dibuje el contorno de la placa en la página «Placa» para verla en 3D",
    ),
    ("Top", "Superior"),
    (
        "Look at the top of the board, straight on",
        "Ver la cara superior de la placa, de frente",
    ),
    ("Bottom", "Inferior"),
    (
        "Look at the bottom of the board, turned over top to bottom",
        "Ver la cara inferior de la placa, volteada de arriba abajo",
    ),
    ("Whole board", "Placa entera"),
    (
        "Bring the whole board back into view (F, or double-click)",
        "Volver a mostrar toda la placa (F, o doble clic)",
    ),
    (
        "Parts are drawn from the 3D models their footprints refer to",
        "Los componentes se dibujan con los modelos 3D a los que remiten sus huellas",
    ),
    (
        "{count} parts have no 3D model to show: their bodies are sized from the pads",
        "{count} componentes no tienen un modelo 3D que mostrar: sus cuerpos están dimensionados a partir de los pads",
    ),
    ("Unplaced {count}", "Sin colocar {count}"),
    (
        "Components not placed yet: still piled at the origin, or outside the board outline",
        "Componentes aún sin colocar: siguen apilados en el origen o están fuera del contorno de la placa",
    ),
    (
        "Component bodies are approximate: sized from the pads, not from the parts",
        "Los cuerpos de los componentes son aproximados: dimensionados a partir de los pads, no de las piezas",
    ),
    (
        "Drag to turn the board · right-drag to move it · scroll to zoom",
        "Arrastre para girar la placa · arrastre con el botón derecho para moverla · desplace para acercar",
    ),
];
