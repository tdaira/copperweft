//! Simplified Chinese for `copperweft-io-kicad` and `copperweft-place`.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    ("Opening the imported project…", "正在打开导入的项目…"),
    (
        "Courtyards converted to bounding boxes",
        "元件占位区转换为外接矩形",
    ),
    ("KiCad compatibility check", "KiCad 兼容性检查"),
    ("Resolve errors before importing.", "请先修复错误再导入。"),
    ("I accept the listed omissions.", "我接受上述数据缺失。"),
    ("Copy report", "复制报告"),
    ("Import KiCad project", "导入 KiCad 项目"),
    (
        "Import report saved in kicad-import.json",
        "报告已保存到 kicad-import.json",
    ),
    (
        "Project rules (estimate) {errors} · Copperweft DRC {total} · Unrouted {open}",
        "项目规则（估算）{errors} · Copperweft DRC {total} · 未布线 {open}",
    ),
    ("Project estimate unavailable", "无法估算项目规则"),
    (
        "Components {parts} · Nets {nets} · Tracks {tracks} · Vias {vias}",
        "元件 {parts} · 网络 {nets} · 走线 {tracks} · 过孔 {vias}",
    ),
    ("Blocking errors", "阻止导入的错误"),
    ("Omitted data", "将丢失的数据"),
    ("Conversions and defaults", "转换和默认值"),
    ("Copperweft DRC", "Copperweft DRC"),
    (
        "Copperweft DRC errors {errors} · Unrouted {open}. KiCad DRC was not run.",
        "Copperweft DRC 错误 {errors} · 未布线 {open}。未运行 KiCad DRC。",
    ),
    ("Custom design rules omitted", "忽略自定义设计规则"),
    ("Unspecified finish uses HASL", "未指定表面处理时使用 HASL"),
    ("Dielectric plies combined", "合并介质子层"),
    ("Default dielectric permittivity", "默认介电常数"),
    ("Standard stackup used", "使用标准叠层"),
    ("Arcs converted to polylines", "圆弧转折线"),
    ("Curved edges converted to polylines", "曲线边缘转折线"),
    ("Copper text omitted", "忽略铜层文字"),
    ("Drawings or groups omitted", "忽略图形或分组"),
    ("Generated teardrops omitted", "忽略泪滴"),
    ("Sheet placement rules omitted", "忽略按页放置规则"),
    ("Zones split by layer", "按层拆分覆铜"),
    ("BOM exclusions omitted", "忽略 BOM 排除项"),
    ("Placement exclusions omitted", "忽略贴装排除项"),
    ("Custom footprint properties omitted", "忽略封装额外属性"),
    (
        "Schematic omitted in board-only mode",
        "仅导入电路板，忽略原理图",
    ),
    ("Hierarchical sheets omitted", "忽略层次页"),
    (
        "Hierarchical sheets flattened into one sheet. Child drawings and wiring omitted",
        "层次页合并为一张原理图，忽略子页的图形和布线路径。",
    ),
    (
        "Power or schematic-only symbols omitted",
        "忽略电源和原理图专用符号",
    ),
    (
        "Sheet labels, marks or drawings omitted",
        "忽略标签、标记或图形",
    ),
    (
        "Wire paths omitted. Connectivity comes from the PCB",
        "忽略导线路径，使用电路板连接",
    ),
    ("Multiple units grouped by reference", "按位号合并单元"),
    ("Copperweft rule defaults used", "使用 Copperweft 默认规则"),
    ("Board rules omitted", "忽略电路板规则"),
    ("Net class fields omitted", "忽略网络类部分设置"),
    (
        "Project rules omitted in PCB-only mode",
        "仅导入 PCB，忽略项目规则",
    ),
    ("Unrouted connections", "未布线连接"),
    (
        "Select .kicad_sch to link a schematic to its matching PCB. Connections come from the PCB. Sheet placement rules are omitted. Project files import class dimensions, exact assignments and selected minima. Other rules and missing stackup values use defaults. Verify layer thicknesses and finish. Drawings, copper text, teardrops, sourcing and BOM/placement exclusions are omitted. Cached fills use KiCad rules. Check clearances and connectivity before fabrication.",
        "选择 .kicad_sch 可将原理图与同名电路板关联。连接以电路板为准，忽略按页放置规则。项目提供网络类尺寸、精确分配和部分最小值。其他规则和缺失的叠层数据使用默认值。请核对各层厚度和表面处理。省略图形、铜层文字、泪滴、采购信息和物料清单及贴装排除设置。已保存的覆铜遵循 KiCad 规则。制造前请检查间距和连接。",
    ),
    (
        "Import a KiCad board into a new project. Save changes first.",
        "将 KiCad 电路板导入新项目。请先保存更改。",
    ),
    (
        "Cannot represent the slot drill {width}×{height} of pad {pad}",
        "无法表示焊盘 {pad} 的槽孔 {width}×{height}",
    ),
    (
        "The custom shape of pad {pad} is split into {pieces} islands",
        "焊盘 {pad} 的自定义形状被分成了 {pieces} 个孤岛",
    ),
    (
        "Cannot represent the zone connection setting {setting} of pad {pad}",
        "无法表示焊盘 {pad} 的敷铜连接设置 {setting}",
    ),
    (
        "Cannot represent the attribute {attribute} of pad {pad}",
        "无法表示焊盘 {pad} 的属性 {attribute}",
    ),
];
