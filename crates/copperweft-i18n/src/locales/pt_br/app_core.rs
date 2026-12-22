//! Brazilian Portuguese for the application's core files.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    ("{path} does not exist", "{path} não existe"),
    ("Opened the demo board", "Placa de demonstração aberta"),
    ("Opened {path}", "{path} aberto"),
    (
        "{status} ({count} footprints differ from the library)",
        "{status} (footprints diferentes da biblioteca: {count})",
    ),
    ("Could not open {path}", "Não foi possível abrir {path}"),
    (
        "{path} is not a Copperweft project. Starting with an empty board",
        "{path} não é um projeto do Copperweft. Iniciando com uma placa vazia",
    ),
    (
        "Creating a new project at {path}",
        "Criando um novo projeto em {path}",
    ),
    ("New board", "Nova placa"),
    (
        "Nothing to route ({failed} could not be routed)",
        "Nada a rotear (não roteadas: {failed})",
    ),
    ("Proposal: {count} changes", "Alterações propostas: {count}"),
    ("Cannot route: {why}", "Não é possível rotear: {why}"),
    (
        "the routing grid's pitch is zero or negative",
        "o passo da grade de roteamento é zero ou negativo",
    ),
    (
        "there is no area or no layer to route on",
        "não há área ou camada para rotear",
    ),
    (
        "the routing grid is too large ({nodes} cells); use a coarser pitch",
        "a grade de roteamento é grande demais ({nodes} células); use um passo mais grosso",
    ),
    ("Accepted {count} changes", "Alterações aceitas: {count}"),
    (
        "Accepted {count} changes (refilled {filled} zones)",
        "Alterações aceitas: {count} (zonas repreenchidas: {filled})",
    ),
    ("Cannot accept: {why}", "Não é possível aceitar: {why}"),
    ("No symbol", "Nenhum símbolo"),
    (
        "Enter where the symbols are (the place that holds `.kicad_sym`)",
        "Informe onde estão os símbolos (o local que contém os `.kicad_sym`)",
    ),
    ("No `.kicad_sym` in {path}", "Nenhum `.kicad_sym` em {path}"),
    (
        "{path} had no symbol matching this board's part numbers",
        "{path} não tinha nenhum símbolo correspondente aos números de peça desta placa",
    ),
    ("Imported {count} symbols", "Símbolos importados: {count}"),
    (
        "Cannot run ERC without symbols. Import them first",
        "Não é possível executar o ERC sem símbolos. Importe-os primeiro",
    ),
    (
        "ERC: {errors} errors / {warnings} warnings ({checked} nets decided, {skipped} undecided)",
        "ERC: erros: {errors} / avisos: {warnings} (redes avaliadas: {checked}, não avaliadas: {skipped})",
    ),
    (
        "DRC could not run to the end",
        "Não foi possível executar o DRC até o fim",
    ),
    (
        "Enter a name to save under",
        "Informe o nome com que salvar",
    ),
    (
        "Cannot save: someone else is writing and the turn to write has not come. Wait a little, read again, and retry",
        "Não é possível salvar: alguém mais está gravando e a vez de gravar ainda não chegou. Aguarde um pouco, leia novamente e tente de novo",
    ),
    (
        "Cannot save: someone else rewrote the project between reading and writing (revision {from} → {to}, {by}). Read the current state again (status, board placement and so on) and retry",
        "Não é possível salvar: alguém mais reescreveu o projeto entre a leitura e a gravação (revisão {from} → {to}, {by}). Leia novamente o estado atual (status, board placement etc.) e tente de novo",
    ),
    ("Saved to {path}", "Salvo em {path}"),
    ("Cannot save: {why}", "Não é possível salvar: {why}"),
    ("Save as", "Salvar como"),
    (
        "A project is created as a folder. A relative name is a path from where the program was started.",
        "Um projeto é criado como uma pasta. Um nome relativo é um caminho a partir de onde o programa foi iniciado.",
    ),
    ("Save", "Salvar"),
    ("Cancel", "Cancelar"),
    ("Cancelled saving", "Salvamento cancelado"),
    (
        "Choose where to save the project (a .cwft folder is created)",
        "Escolha onde salvar o projeto (uma pasta .cwft é criada)",
    ),
    (
        "Cannot copy the project to {path}: {why}",
        "Não é possível copiar o projeto para {path}: {why}",
    ),
    (
        "Choose a project (a .cwft folder) — unsaved changes will be discarded",
        "Escolha um projeto (uma pasta .cwft) — as alterações não salvas serão descartadas",
    ),
    (
        "Choose a project (a .cwft folder)",
        "Escolha um projeto (uma pasta .cwft)",
    ),
    ("Cancelled opening", "Abertura cancelada"),
    (
        "{name} is not a Copperweft project",
        "{name} não é um projeto do Copperweft",
    ),
    ("Start a new board", "Iniciar uma nova placa"),
    (
        "There are unsaved changes. Discard them and start a new board?",
        "Há alterações não salvas. Descartá-las e iniciar uma nova placa?",
    ),
    ("Discard and start", "Descartar e iniciar"),
    (
        "Components on the schematic cannot be deleted here. Remove them on the schematic page: {references}",
        "Componentes do esquemático não podem ser excluídos aqui. Remova-os na página do esquemático: {references}",
    ),
    (
        "There are unsaved changes. Save them before closing?",
        "Há alterações não salvas. Salvá-las antes de fechar?",
    ),
    ("Save and close", "Salvar e fechar"),
    ("Discard and close", "Descartar e fechar"),
    ("This cannot be undone.", "Esta ação não pode ser desfeita."),
    ("Discard and revert", "Descartar e reverter"),
    ("{reference} is marked DNP", "{reference} marcado como DNP"),
    (
        "{reference} is no longer marked DNP",
        "{reference} não está mais marcado como DNP",
    ),
    (
        "The Del key does not delete components. Use the delete button",
        "A tecla Del não exclui componentes. Use o botão de excluir",
    ),
    ("Open a project", "Abrir um projeto"),
    (
        "Enter the path to the project folder (.cwft). A relative path starts from where the program was started.",
        "Informe o caminho da pasta do projeto (.cwft). Um caminho relativo parte de onde o programa foi iniciado.",
    ),
    (
        "Unsaved changes will be discarded",
        "As alterações não salvas serão descartadas",
    ),
    ("Open", "Abrir"),
    (
        "The name to save under is empty",
        "O nome com que salvar está vazio",
    ),
    (
        "{path} already exists and is not a Copperweft project. Use another name",
        "{path} já existe e não é um projeto do Copperweft. Use outro nome",
    ),
    ("Clearance", "Folga"),
    ("Keepout", "Área restrita"),
    ("Board edge", "Borda da placa"),
    (
        "Fab minimum track width",
        "Largura mínima de trilha do fabricante",
    ),
    ("Fab minimum clearance", "Espaçamento mínimo do fabricante"),
    (
        "{label} violations: {count}",
        "{label} — violações: {count}",
    ),
    ("No board outline", "Sem contorno da placa"),
    (
        "{violations}. Fix them before exporting",
        "{violations}. Corrija-as antes de exportar",
    ),
    (", ", ", "),
    (
        "Wrote {count} files to {dir}",
        "Arquivos gravados em {dir}: {count}",
    ),
    ("Cannot export: {why}", "Não é possível exportar: {why}"),
    (
        "Choose the folder for the fabrication files (it is created if it does not exist)",
        "Escolha a pasta dos arquivos de fabricação (ela é criada se não existir)",
    ),
    ("Cancelled exporting", "Exportação cancelada"),
    (
        "{path} is a file, not a folder",
        "{path} é um arquivo, não uma pasta",
    ),
    (
        "Enter the board outline's width and height in mm",
        "Informe a largura e a altura do contorno da placa em mm",
    ),
    (
        "The board outline's width and height must be greater than 0",
        "A largura e a altura do contorno da placa devem ser maiores que 0",
    ),
    (
        "Set the board outline to {width} × {height} mm",
        "Contorno da placa definido como {width} × {height} mm",
    ),
    ("L{layer}  Tracks {tracks}", "L{layer}  Trilhas: {tracks}"),
    (" / Zones {nets}", " / Zonas: {nets}"),
    ("No net is selected", "Nenhuma rede selecionada"),
    ("Set {net} to \"{role}\"", "{net} definida como “{role}”"),
    ("No component is selected", "Nenhum componente selecionado"),
    ("Nothing changed", "Nada foi alterado"),
    (
        "Set value \"{value}\" and part number \"{mpn}\"",
        "Valor “{value}” e número de peça “{mpn}” definidos",
    ),
    (
        "Select 2 nets to make a pair that may be joined",
        "Selecione 2 redes para formar um par que pode ser unido",
    ),
    (
        "A net cannot be tied to itself",
        "Uma rede não pode ser unida a ela mesma",
    ),
    (
        "{a} and {b} are already a pair that may be joined",
        "{a} e {b} já são um par que pode ser unido",
    ),
    (
        "Made {a} and {b} a pair that may be joined",
        "{a} e {b} agora são um par que pode ser unido",
    ),
    (
        "Placed {reference}. Drag to move it",
        "{reference} posicionado. Arraste para mover",
    ),
    (
        "Deleted {count} objects (Ctrl+Z brings them back)",
        "Objetos excluídos: {count} (Ctrl+Z os traz de volta)",
    ),
    ("Refilled {filled} zones", "Zonas repreenchidas: {filled}"),
    ("Cancelled", "Cancelado"),
    (
        "Box-selected: {count} objects",
        "Selecionados por área: {count}",
    ),
    ("Schematic", "Esquemático"),
    ("Layout", "Layout"),
    ("Unrouted {count}", "Não roteadas: {count}"),
    (
        "Press X to switch. The selected component stays selected on the other page",
        "Pressione X para alternar. O componente selecionado continua selecionado na outra página",
    ),
    ("Page: {page}", "Página: {page}"),
    (
        "There is no schematic yet. Give an instruction in \"AI\" below, or add parts from the \"Components\" tab",
        "Ainda não há esquemático. Dê uma instrução em “IA”, abaixo, ou adicione componentes na aba “Componentes”",
    ),
    (
        "Moved {reference} (automatic rearrangement will not move it)",
        "{reference} movido (a reorganização automática não o moverá)",
    ),
    (
        "Editing is locked while the AI is working",
        "A edição fica bloqueada enquanto a IA trabalha",
    ),
    ("Net {net} ({pins} pins)", "Rede {net} (pinos: {pins})"),
    (
        "Wire: press the pin to connect · S returns to select",
        "Fio: pressione o pino a conectar · S volta à seleção",
    ),
    (
        "Press the pin to connect to · Esc / right click cancels",
        "Pressione o pino de destino · Esc / clique direito cancela",
    ),
    (
        "Click to select · Drag to move a component · R rotates · Del removes · W wires · Right drag pans the view",
        "Clique para selecionar · Arraste para mover um componente · R gira · Del remove · W liga com fio · Arraste com o botão direito para deslocar a vista",
    ),
    (
        "AI is working — editing is locked (looking and zooming still work)",
        "A IA está trabalhando — a edição está bloqueada (visualizar e aplicar zoom continuam funcionando)",
    ),
    (
        "The project was rewritten elsewhere ({by}). Saving will overwrite it with what is here",
        "O projeto foi reescrito em outro lugar ({by}). Salvar o substituirá pelo que está aqui",
    ),
    ("Loaded: {by}", "Carregado: {by}"),
    (
        "Editing is locked while the AI is working. The last action was undone",
        "A edição fica bloqueada enquanto a IA trabalha. A última ação foi desfeita",
    ),
    ("Chip 0402", "Chip 0402"),
    ("Chip 0603", "Chip 0603"),
    ("Chip 0805", "Chip 0805"),
    ("Chip 1206", "Chip 1206"),
    ("Pin header 1x4", "Barra de pinos 1x4"),
    ("Language", "Idioma"),
    ("Language: {name}", "Idioma: {name}"),
    // The 3D preview (`view3d.rs`)
    ("3D", "3D"),
    (
        "The board as it will be made: solder mask, silkscreen and component bodies. Nothing can be edited here",
        "A placa como será fabricada: máscara de solda, serigrafia e corpos dos componentes. Nada pode ser editado aqui",
    ),
    (
        "Draw the board outline on the layout page to see the board in 3D",
        "Desenhe o contorno da placa na página de layout para ver a placa em 3D",
    ),
    ("Top", "Superior"),
    (
        "Look at the top of the board, straight on",
        "Ver a face superior da placa, de frente",
    ),
    ("Bottom", "Inferior"),
    (
        "Look at the bottom of the board, turned over top to bottom",
        "Ver a face inferior da placa, virada de cima para baixo",
    ),
    ("Whole board", "Placa inteira"),
    (
        "Bring the whole board back into view (F, or double-click)",
        "Trazer a placa inteira de volta à vista (F, ou duplo clique)",
    ),
    (
        "Parts are drawn from the 3D models their footprints refer to",
        "Os componentes são desenhados a partir dos modelos 3D referenciados pelos footprints",
    ),
    (
        "{count} parts have no 3D model to show: their bodies are sized from the pads",
        "{count} componentes não têm modelo 3D para mostrar: seus corpos são dimensionados pelos pads",
    ),
    ("Unplaced {count}", "Não posicionados: {count}"),
    (
        "Components not placed yet: still piled at the origin, or outside the board outline",
        "Componentes ainda não posicionados: empilhados na origem ou fora do contorno da placa",
    ),
    (
        "Component bodies are approximate: sized from the pads, not from the parts",
        "Os corpos dos componentes são aproximados: dimensionados pelos pads, não pelas peças",
    ),
    (
        "Drag to turn the board · right-drag to move it · scroll to zoom",
        "Arraste para girar a placa · arraste com o botão direito para movê-la · role para aplicar zoom",
    ),
];
