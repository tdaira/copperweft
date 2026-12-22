//! Simplified Chinese for the application's core files.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    ("{path} does not exist", "{path} 不存在"),
    ("Opened the demo board", "已打开演示电路板"),
    ("Opened {path}", "已打开 {path}"),
    (
        "{status} ({count} footprints differ from the library)",
        "{status}（有 {count} 个封装与库不一致）",
    ),
    ("Could not open {path}", "无法打开 {path}"),
    (
        "{path} is not a Copperweft project. Starting with an empty board",
        "{path} 不是 Copperweft 项目。将从空电路板开始",
    ),
    ("Creating a new project at {path}", "正在 {path} 新建项目"),
    ("New board", "新电路板"),
    (
        "Nothing to route ({failed} could not be routed)",
        "没有可布的线（{failed} 条无法布通）",
    ),
    ("Proposal: {count} changes", "方案：{count} 处更改"),
    ("Cannot route: {why}", "无法布线：{why}"),
    (
        "the routing grid's pitch is zero or negative",
        "布线网格的间距为零或负数",
    ),
    (
        "there is no area or no layer to route on",
        "没有可布线的区域或层",
    ),
    (
        "the routing grid is too large ({nodes} cells); use a coarser pitch",
        "布线网格过大（{nodes} 个格点）；请使用更粗的间距",
    ),
    ("Accepted {count} changes", "已采纳 {count} 处更改"),
    (
        "Accepted {count} changes (refilled {filled} zones)",
        "已采纳 {count} 处更改（重新填充了 {filled} 块敷铜）",
    ),
    ("Cannot accept: {why}", "无法采纳：{why}"),
    ("No symbol", "没有符号"),
    (
        "Enter where the symbols are (the place that holds `.kicad_sym`)",
        "请输入符号所在位置（存放 `.kicad_sym` 的目录）",
    ),
    ("No `.kicad_sym` in {path}", "{path} 中没有 `.kicad_sym`"),
    (
        "{path} had no symbol matching this board's part numbers",
        "{path} 中没有与此电路板的型号匹配的符号",
    ),
    ("Imported {count} symbols", "已导入 {count} 个符号"),
    (
        "Cannot run ERC without symbols. Import them first",
        "没有符号，无法运行 ERC。请先导入符号",
    ),
    (
        "ERC: {errors} errors / {warnings} warnings ({checked} nets decided, {skipped} undecided)",
        "ERC：错误 {errors} / 警告 {warnings}（已判定 {checked} 个网络，未判定 {skipped} 个）",
    ),
    ("DRC could not run to the end", "DRC 未能运行完成"),
    ("Enter a name to save under", "请输入保存名称"),
    (
        "Cannot save: someone else is writing and the turn to write has not come. Wait a little, read again, and retry",
        "无法保存：其他程序正在写入，尚未轮到本次写入。请稍候，重新读取后再试",
    ),
    (
        "Cannot save: someone else rewrote the project between reading and writing (revision {from} → {to}, {by}). Read the current state again (status, board placement and so on) and retry",
        "无法保存：在读取与写入之间，项目已被他人改写（修订 {from} → {to}，{by}）。请重新读取当前状态（status、board placement 等）后再试",
    ),
    ("Saved to {path}", "已保存到 {path}"),
    ("Cannot save: {why}", "无法保存：{why}"),
    ("Save as", "另存为"),
    (
        "A project is created as a folder. A relative name is a path from where the program was started.",
        "项目以文件夹的形式创建。相对名称是相对于程序启动位置的路径。",
    ),
    ("Save", "保存"),
    ("Cancel", "取消"),
    ("Cancelled saving", "已取消保存"),
    (
        "Choose where to save the project (a .cwft folder is created)",
        "选择项目的保存位置（将创建 .cwft 文件夹）",
    ),
    (
        "Cannot copy the project to {path}: {why}",
        "无法将项目复制到 {path}：{why}",
    ),
    (
        "Choose a project (a .cwft folder) — unsaved changes will be discarded",
        "选择项目（.cwft 文件夹）— 未保存的更改将被丢弃",
    ),
    (
        "Choose a project (a .cwft folder)",
        "选择项目（.cwft 文件夹）",
    ),
    ("Cancelled opening", "已取消打开"),
    (
        "{name} is not a Copperweft project",
        "{name} 不是 Copperweft 项目",
    ),
    ("Start a new board", "新建电路板"),
    (
        "There are unsaved changes. Discard them and start a new board?",
        "有未保存的更改。要丢弃并新建电路板吗？",
    ),
    ("Discard and start", "丢弃并新建"),
    (
        "Components on the schematic cannot be deleted here. Remove them on the schematic page: {references}",
        "原理图中的元件不能在此处删除。请在原理图页面移除: {references}",
    ),
    (
        "There are unsaved changes. Save them before closing?",
        "有未保存的更改。关闭前要保存吗？",
    ),
    ("Save and close", "保存并关闭"),
    ("Discard and close", "丢弃并关闭"),
    ("This cannot be undone.", "此操作无法撤销。"),
    ("Discard and revert", "丢弃并恢复"),
    ("{reference} is marked DNP", "已将 {reference} 标记为 DNP"),
    (
        "{reference} is no longer marked DNP",
        "已取消 {reference} 的 DNP 标记",
    ),
    (
        "The Del key does not delete components. Use the delete button",
        "Del 键不会删除元件。请使用删除按钮",
    ),
    ("Open a project", "打开项目"),
    (
        "Enter the path to the project folder (.cwft). A relative path starts from where the program was started.",
        "请输入项目文件夹（.cwft）的路径。相对路径从程序启动位置算起。",
    ),
    ("Unsaved changes will be discarded", "未保存的更改将被丢弃"),
    ("Open", "打开"),
    ("The name to save under is empty", "保存名称为空"),
    (
        "{path} already exists and is not a Copperweft project. Use another name",
        "{path} 已存在，且不是 Copperweft 项目。请换一个名称",
    ),
    ("Clearance", "间距"),
    ("Keepout", "禁布区"),
    ("Board edge", "板边"),
    ("Fab minimum track width", "工厂最小线宽"),
    ("Fab minimum clearance", "工厂最小间距"),
    ("{label} violations: {count}", "{label}违规：{count}"),
    ("No board outline", "没有板框"),
    (
        "{violations}. Fix them before exporting",
        "{violations}。请修正后再导出",
    ),
    (", ", "、"),
    (
        "Wrote {count} files to {dir}",
        "已向 {dir} 写出 {count} 个文件",
    ),
    ("Cannot export: {why}", "无法导出：{why}"),
    (
        "Choose the folder for the fabrication files (it is created if it does not exist)",
        "选择存放生产文件的文件夹（不存在则创建）",
    ),
    ("Cancelled exporting", "已取消导出"),
    (
        "{path} is a file, not a folder",
        "{path} 是文件，不是文件夹",
    ),
    (
        "Enter the board outline's width and height in mm",
        "请输入板框的宽度和高度（mm）",
    ),
    (
        "The board outline's width and height must be greater than 0",
        "板框的宽度和高度必须大于 0",
    ),
    (
        "Set the board outline to {width} × {height} mm",
        "已将板框设为 {width} × {height} mm",
    ),
    ("L{layer}  Tracks {tracks}", "L{layer}  走线 {tracks}"),
    (" / Zones {nets}", " / 敷铜 {nets}"),
    ("No net is selected", "未选择网络"),
    ("Set {net} to \"{role}\"", "已将 {net} 设为“{role}”"),
    ("No component is selected", "未选择元件"),
    ("Nothing changed", "没有变化"),
    (
        "Set value \"{value}\" and part number \"{mpn}\"",
        "已设置值“{value}”和型号“{mpn}”",
    ),
    (
        "Select 2 nets to make a pair that may be joined",
        "请选择 2 个网络，设为允许相连的网络对",
    ),
    ("A net cannot be tied to itself", "网络不能与自身相连"),
    (
        "{a} and {b} are already a pair that may be joined",
        "{a} 与 {b} 已是允许相连的网络对",
    ),
    (
        "Made {a} and {b} a pair that may be joined",
        "已将 {a} 与 {b} 设为允许相连的网络对",
    ),
    (
        "Placed {reference}. Drag to move it",
        "已放置 {reference}。拖动可移动",
    ),
    (
        "Deleted {count} objects (Ctrl+Z brings them back)",
        "已删除 {count} 个对象（按 Ctrl+Z 可恢复）",
    ),
    ("Refilled {filled} zones", "已重新填充 {filled} 块敷铜"),
    ("Cancelled", "已取消"),
    ("Box-selected: {count} objects", "框选：{count} 个对象"),
    ("Schematic", "原理图"),
    ("Layout", "PCB"),
    ("Unrouted {count}", "未布线 {count}"),
    (
        "Press X to switch. The selected component stays selected on the other page",
        "按 X 切换。所选元件在另一页面中保持选中",
    ),
    ("Page: {page}", "页面：{page}"),
    (
        "There is no schematic yet. Give an instruction in \"AI\" below, or add parts from the \"Components\" tab",
        "尚无原理图。请从下方的“AI”下达指令，或在“元件”选项卡中添加元件",
    ),
    (
        "Moved {reference} (automatic rearrangement will not move it)",
        "已移动 {reference}（自动重新排列时不会移动它）",
    ),
    (
        "Editing is locked while the AI is working",
        "AI 工作期间编辑已锁定",
    ),
    ("Net {net} ({pins} pins)", "网络 {net}（{pins} 个引脚）"),
    (
        "Wire: press the pin to connect · S returns to select",
        "连线：点击要连接的引脚 · 按 S 返回选择",
    ),
    (
        "Press the pin to connect to · Esc / right click cancels",
        "点击要连接到的引脚 · Esc / 右键取消",
    ),
    (
        "Click to select · Drag to move a component · R rotates · Del removes · W wires · Right drag pans the view",
        "点击选择 · 拖动移动元件 · R 旋转 · Del 移除 · W 连线 · 右键拖动平移视图",
    ),
    (
        "AI is working — editing is locked (looking and zooming still work)",
        "AI 正在工作 — 编辑已锁定（仍可查看和缩放）",
    ),
    (
        "The project was rewritten elsewhere ({by}). Saving will overwrite it with what is here",
        "项目已在别处被改写（{by}）。保存将以此处的内容覆盖",
    ),
    ("Loaded: {by}", "已载入：{by}"),
    (
        "Editing is locked while the AI is working. The last action was undone",
        "AI 工作期间编辑已锁定。上一步操作已撤销",
    ),
    ("Chip 0402", "贴片 0402"),
    ("Chip 0603", "贴片 0603"),
    ("Chip 0805", "贴片 0805"),
    ("Chip 1206", "贴片 1206"),
    ("Pin header 1x4", "排针 1x4"),
    ("Language", "语言"),
    ("Language: {name}", "语言：{name}"),
    // The 3D preview (`view3d.rs`)
    ("3D", "3D"),
    (
        "The board as it will be made: solder mask, silkscreen and component bodies. Nothing can be edited here",
        "制成后的电路板：阻焊、丝印和元件外形。此处不能编辑",
    ),
    (
        "Draw the board outline on the layout page to see the board in 3D",
        "在 PCB 页面画出板框后，即可查看电路板的 3D 效果",
    ),
    ("Top", "顶面"),
    (
        "Look at the top of the board, straight on",
        "正对着看电路板的顶面",
    ),
    ("Bottom", "底面"),
    (
        "Look at the bottom of the board, turned over top to bottom",
        "看电路板的底面（上下翻转）",
    ),
    ("Whole board", "整板"),
    (
        "Bring the whole board back into view (F, or double-click)",
        "让整块电路板回到视野中（F，或双击）",
    ),
    (
        "Parts are drawn from the 3D models their footprints refer to",
        "元件按封装引用的 3D 模型绘制",
    ),
    (
        "{count} parts have no 3D model to show: their bodies are sized from the pads",
        "{count} 个元件没有可显示的 3D 模型：外形按焊盘推算大小",
    ),
    ("Unplaced {count}", "未放置 {count}"),
    (
        "Components not placed yet: still piled at the origin, or outside the board outline",
        "尚未放置的元件数量（仍堆叠在原点，或位于板框之外）",
    ),
    (
        "Component bodies are approximate: sized from the pads, not from the parts",
        "元件外形为近似：按焊盘推算大小，并非实际元件",
    ),
    (
        "Drag to turn the board · right-drag to move it · scroll to zoom",
        "拖动旋转电路板 · 右键拖动平移 · 滚轮缩放",
    ),
];
