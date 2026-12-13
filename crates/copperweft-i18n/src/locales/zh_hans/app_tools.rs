//! Simplified Chinese for the autoroute proposal and the schematic editor.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    ("The board is empty", "电路板为空"),
    ("Autoroute", "自动布线"),
    ("Select", "选择"),
    ("Wire", "连线"),
    ("not connected to anything", "未连接"),
    ("{pin} ({name}) — {net}", "{pin}（{name}）— {net}"),
    (
        "Editing is not possible while the AI is working",
        "AI 工作期间无法编辑",
    ),
    ("Cannot change: {why}", "无法更改：{why}"),
    (
        ". Connected (labels with the same name), but no wire is drawn: {why}",
        "。已连接（同名网络标签），但未绘制导线：{why}",
    ),
    (
        "That is the same pin. Click a different pin",
        "这是同一个引脚。请点击其他引脚",
    ),
    ("Connect {from} and {to}", "连接 {from} 与 {to}"),
    ("Already connected ({name})", "已连接（{name}）"),
    (
        "Connected {from} and {to} (new net {name}){note}",
        "已连接 {from} 与 {to}（新网络 {name}）{note}",
    ),
    (
        "Connected {pin} to {name}{note}",
        "已将 {pin} 连接到 {name}{note}",
    ),
    (
        "Cannot merge {keep} and {gone}: both have tracks you routed, or zones, on the board. Remove one of them on the layout page first",
        "无法合并 {keep} 与 {gone}：两者在电路板上都有人工布的走线或敷铜。请先在 PCB 页面移除其中一方",
    ),
    (
        "Merged {gone} into {keep} (Ctrl+Z if that is wrong){note}",
        "已将 {gone} 合并到 {keep}（如有误请按 Ctrl+Z）{note}",
    ),
    ("{pin} is not connected to anything", "{pin} 未连接"),
    ("Disconnect {pin} from {name}", "将 {pin} 从 {name} 断开"),
    (
        "Disconnected {pin} from {name}",
        "已将 {pin} 从 {name} 断开",
    ),
    (
        "Remove {references} from the circuit",
        "将 {references} 从电路中移除",
    ),
    (
        "Removed {references} from the circuit (also gone from the board; Ctrl+Z if that is wrong)",
        "已将 {references} 从电路中移除（电路板上也一并移除；如有误请按 Ctrl+Z）",
    ),
    ("The value is unchanged", "值没有变化"),
    (
        "Set the value of {reference} to {value}",
        "将 {reference} 的值设为 {value}",
    ),
    (
        "Changed the value of {reference} to {value}",
        "已将 {reference} 的值改为 {value}",
    ),
    (
        "Save under a name first (the library is kept beside the project)",
        "请先命名保存（库存放在项目旁）",
    ),
    ("Library {path}: {why}", "库 {path}：{why}"),
    ("Part {mpn} is not in the library", "库中没有元件 {mpn}"),
    (
        "Add {reference} ({mpn}) to the circuit",
        "将 {reference}（{mpn}）添加到电路",
    ),
    (
        "Added {reference} ({mpn}). Connect its pins with the wire tool (W)",
        "已添加 {reference}（{mpn}）。请用连线工具（W）连接其引脚",
    ),
    ("Undid: moving {reference}", "已撤销：移动 {reference}"),
    ("Nothing to undo", "没有可撤销的操作"),
    ("Undid: {label}", "已撤销：{label}"),
    ("Redid: moving {reference}", "已重做：移动 {reference}"),
    ("Nothing to redo", "没有可重做的操作"),
    ("Redid: {label}", "已重做：{label}"),
    (
        "Nothing is selected to delete (click a component or a pin)",
        "未选择要删除的对象（请点击元件或引脚）",
    ),
    (
        "Select: click a component to select it, drag to move it. Click a pin to see what it connects to",
        "选择：点击元件可选中，拖动可移动。点击引脚可查看其连接",
    ),
    (
        "Wire: click the two pins to connect, one after the other (Esc to cancel)",
        "连线：依次点击要连接的两个引脚（Esc 取消）",
    ),
    (
        "From {pin}. Click the pin to connect it to (Esc to cancel)",
        "从 {pin} 开始。请点击要连接到的引脚（Esc 取消）",
    ),
    ("Cancelled. Click on a pin", "已取消。请点击引脚"),
    (
        "Click on a pin (a pin is the short line coming out of a component)",
        "请点击引脚（引脚是从元件伸出的短线）",
    ),
    ("Pin {pin}", "引脚 {pin}"),
    ("Disconnect from net", "从网络断开"),
    (
        "Disconnect this pin from the net it is connected to (Del)",
        "将此引脚从其所连接的网络断开 (Del)",
    ),
    (
        "To connect it, click this pin and the pin to connect it to with the wire tool (W).",
        "要连接它，请用连线工具（W）点击此引脚和要连接到的引脚。",
    ),
    (
        "{others} more selected. The one shown is the first.",
        "另外还选中了 {others} 个。显示的是第一个。",
    ),
    ("{role} · {count} pins", "{role} · {count} 个引脚"),
    ("Net {name}", "网络 {name}"),
    (
        "Change its role in the \"Nets\" tab.",
        "请在“网络”选项卡中更改其用途。",
    ),
    ("Nothing selected", "未选择任何对象"),
    (
        "Click a component to change its value, or a pin to see what it connects to. Connect with the wire tool (W); add components in the \"Components\" tab. Anything about the schematic as a whole is in the \"Overview\" tab.",
        "点击元件可更改其值，点击引脚可查看其连接。连接请用连线工具（W）；添加元件请到“元件”选项卡。与整张原理图有关的内容在“概览”选项卡中。",
    ),
    ("What the circuit contains", "电路内容"),
    ("Components", "元件"),
    ("Nets", "网络"),
    ("On the schematic", "原理图上"),
    ("Arrangement", "排列"),
    (
        "Arranged automatically by functional block. Components you have moved stay where they are.",
        "按功能块自动排列。你移动过的元件保持原位。",
    ),
    ("Rearrange the schematic", "重新排列原理图"),
    (
        "Rearrange automatically. Components you have moved stay where they are",
        "自动重新排列。你移动过的元件保持原位",
    ),
    ("Rearranged the schematic", "已重新排列原理图"),
    ("Component {reference}", "元件 {reference}"),
    ("Value (e.g. 100nF)", "值（例：100nF）"),
    ("Change value", "更改值"),
    ("Remove from circuit", "从电路中移除"),
    (
        "Remove this component from the circuit. It is removed from the board too (Del)",
        "将此元件从电路中移除。电路板上也一并移除 (Del)",
    ),
    ("Pins and connections", "引脚与连接"),
    ("{count} pins", "{count} 个引脚"),
    ("Add to the circuit from the library", "从库添加到电路"),
    ("{count} parts", "{count} 个元件"),
    ("Filter by part number or description", "按型号或描述筛选"),
    ("Reload", "重新载入"),
    (
        "Reload the library (library/ beside the project)",
        "重新载入库（项目旁的 library/）",
    ),
    (
        "The library has no parts. Add some with \"Import a KiCad part\" below, or ask the AI.",
        "库中没有元件。请用下方的“导入 KiCad 元件”添加，或请求 AI。",
    ),
    ("No part matches.", "没有匹配的元件。"),
    ("Add to the schematic", "添加到原理图"),
    (
        "Select a part from the list above",
        "请从上方列表中选择元件",
    ),
    (
        "Placed at the centre of the view. Then drag it into place and connect its pins with the wire tool",
        "放置在视图中心。之后将其拖到合适的位置，并用连线工具连接其引脚",
    ),
];
