//! Brazilian Portuguese for the autoroute proposal and the schematic editor.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    ("The board is empty", "A placa está vazia"),
    ("Autoroute", "Roteamento automático"),
    ("Select", "Selecionar"),
    ("Wire", "Fio"),
    ("not connected to anything", "sem conexão com nada"),
    ("{pin} ({name}) — {net}", "{pin} ({name}) — {net}"),
    (
        "Editing is not possible while the AI is working",
        "Não é possível editar enquanto a IA trabalha",
    ),
    ("Cannot change: {why}", "Não é possível alterar: {why}"),
    (
        ". Connected (labels with the same name), but no wire is drawn: {why}",
        ". Conectado (rótulos com o mesmo nome), mas nenhum fio foi desenhado: {why}",
    ),
    (
        "That is the same pin. Click a different pin",
        "É o mesmo pino. Clique em um pino diferente",
    ),
    ("Connect {from} and {to}", "Conectar {from} e {to}"),
    ("Already connected ({name})", "Já conectado ({name})"),
    (
        "Connected {from} and {to} (new net {name}){note}",
        "{from} e {to} conectados (nova rede {name}){note}",
    ),
    (
        "Connected {pin} to {name}{note}",
        "{pin} conectado a {name}{note}",
    ),
    (
        "Cannot merge {keep} and {gone}: both have tracks you routed, or zones, on the board. Remove one of them on the layout page first",
        "Não é possível mesclar {keep} e {gone}: ambas têm na placa trilhas roteadas por você ou zonas. Remova primeiro as de uma delas na página de layout",
    ),
    (
        "Merged {gone} into {keep} (Ctrl+Z if that is wrong){note}",
        "{gone} mesclada em {keep} (Ctrl+Z se estiver errado){note}",
    ),
    (
        "{pin} is not connected to anything",
        "{pin} não está conectado a nada",
    ),
    (
        "Disconnect {pin} from {name}",
        "Desconectar {pin} de {name}",
    ),
    (
        "Disconnected {pin} from {name}",
        "{pin} desconectado de {name}",
    ),
    (
        "Remove {references} from the circuit",
        "Remover {references} do circuito",
    ),
    (
        "Removed {references} from the circuit (also gone from the board; Ctrl+Z if that is wrong)",
        "Removido do circuito: {references} (também sai da placa; Ctrl+Z se estiver errado)",
    ),
    ("The value is unchanged", "O valor não mudou"),
    (
        "Set the value of {reference} to {value}",
        "Definir o valor de {reference} como {value}",
    ),
    (
        "Changed the value of {reference} to {value}",
        "Valor de {reference} alterado para {value}",
    ),
    (
        "Save under a name first (the library is kept beside the project)",
        "Salve com um nome primeiro (a biblioteca fica ao lado do projeto)",
    ),
    ("Library {path}: {why}", "Biblioteca {path}: {why}"),
    (
        "Part {mpn} is not in the library",
        "A peça {mpn} não está na biblioteca",
    ),
    (
        "Add {reference} ({mpn}) to the circuit",
        "Adicionar {reference} ({mpn}) ao circuito",
    ),
    (
        "Added {reference} ({mpn}). Connect its pins with the wire tool (W)",
        "{reference} ({mpn}) adicionado. Conecte seus pinos com a ferramenta de fio (W)",
    ),
    ("Undid: moving {reference}", "Desfeito: mover {reference}"),
    ("Nothing to undo", "Nada a desfazer"),
    ("Undid: {label}", "Desfeito: {label}"),
    ("Redid: moving {reference}", "Refeito: mover {reference}"),
    ("Nothing to redo", "Nada a refazer"),
    ("Redid: {label}", "Refeito: {label}"),
    (
        "Nothing is selected to delete (click a component or a pin)",
        "Nada selecionado para excluir (clique em um componente ou em um pino)",
    ),
    (
        "Select: click a component to select it, drag to move it. Click a pin to see what it connects to",
        "Selecionar: clique em um componente para selecioná-lo, arraste para movê-lo. Clique em um pino para ver a que ele se conecta",
    ),
    (
        "Wire: click the two pins to connect, one after the other (Esc to cancel)",
        "Fio: clique nos dois pinos a conectar, um após o outro (Esc para cancelar)",
    ),
    (
        "From {pin}. Click the pin to connect it to (Esc to cancel)",
        "A partir de {pin}. Clique no pino de destino (Esc para cancelar)",
    ),
    ("Cancelled. Click on a pin", "Cancelado. Clique em um pino"),
    (
        "Click on a pin (a pin is the short line coming out of a component)",
        "Clique em um pino (um pino é a linha curta que sai de um componente)",
    ),
    ("Pin {pin}", "Pino {pin}"),
    ("Disconnect from net", "Desconectar da rede"),
    (
        "Disconnect this pin from the net it is connected to (Del)",
        "Desconectar este pino da rede à qual está conectado (Del)",
    ),
    (
        "To connect it, click this pin and the pin to connect it to with the wire tool (W).",
        "Para conectá-lo, clique neste pino e no pino de destino com a ferramenta de fio (W).",
    ),
    (
        "{others} more selected. The one shown is the first.",
        "Outros selecionados: {others}. O exibido é o primeiro.",
    ),
    ("{role} · {count} pins", "{role} · pinos: {count}"),
    ("Net {name}", "Rede {name}"),
    (
        "Change its role in the \"Nets\" tab.",
        "Altere o papel dela na aba “Redes”.",
    ),
    ("Nothing selected", "Nada selecionado"),
    (
        "Click a component to change its value, or a pin to see what it connects to. Connect with the wire tool (W); add components in the \"Components\" tab. Anything about the schematic as a whole is in the \"Overview\" tab.",
        "Clique em um componente para alterar seu valor ou em um pino para ver a que ele se conecta. Conecte com a ferramenta de fio (W); adicione componentes na aba “Componentes”. O que diz respeito ao esquemático como um todo está na aba “Geral”.",
    ),
    ("What the circuit contains", "Conteúdo do circuito"),
    ("Components", "Componentes"),
    ("Nets", "Redes"),
    ("On the schematic", "No esquemático"),
    ("Arrangement", "Disposição"),
    (
        "Arranged automatically by functional block. Components you have moved stay where they are.",
        "Disposição automática por bloco funcional. Os componentes que você moveu ficam onde estão.",
    ),
    ("Rearrange the schematic", "Reorganizar o esquemático"),
    (
        "Rearrange automatically. Components you have moved stay where they are",
        "Reorganizar automaticamente. Os componentes que você moveu ficam onde estão",
    ),
    ("Rearranged the schematic", "Esquemático reorganizado"),
    ("Component {reference}", "Componente {reference}"),
    ("Value (e.g. 100nF)", "Valor (ex.: 100nF)"),
    ("Change value", "Alterar valor"),
    ("Remove from circuit", "Remover do circuito"),
    (
        "Remove this component from the circuit. It is removed from the board too (Del)",
        "Remover este componente do circuito. Ele também é removido da placa (Del)",
    ),
    ("Pins and connections", "Pinos e conexões"),
    ("{count} pins", "Pinos: {count}"),
    (
        "Add to the circuit from the library",
        "Adicionar ao circuito a partir da biblioteca",
    ),
    ("{count} parts", "Peças: {count}"),
    (
        "Filter by part number or description",
        "Filtrar por número de peça ou descrição",
    ),
    ("Reload", "Recarregar"),
    (
        "Reload the library (library/ beside the project)",
        "Recarregar a biblioteca (library/ ao lado do projeto)",
    ),
    (
        "The library has no parts. Add some with \"Import a KiCad part\" below, or ask the AI.",
        "A biblioteca não tem peças. Adicione algumas com “Importar uma peça do KiCad”, abaixo, ou peça à IA.",
    ),
    ("No part matches.", "Nenhuma peça corresponde."),
    ("Add to the schematic", "Adicionar ao esquemático"),
    (
        "Select a part from the list above",
        "Selecione uma peça na lista acima",
    ),
    (
        "Placed at the centre of the view. Then drag it into place and connect its pins with the wire tool",
        "A peça é posicionada no centro da vista. Depois, arraste-a até o lugar e conecte seus pinos com a ferramenta de fio",
    ),
];
