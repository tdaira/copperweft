//! Simplified Chinese for `copperweft-io-kicad` and `copperweft-place`.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    (
        "Select .kicad_sch to link a flat sheet to its matching PCB. Connections come from the PCB. Sheet placement rules are omitted. Project files import class dimensions, exact assignments and selected minima. Other rules and missing stackup values use defaults. Verify layer thicknesses and finish. Drawings, copper text, teardrops, sourcing and BOM/placement exclusions are omitted. Cached fills use KiCad rules. Check clearances and connectivity before fabrication.",
        "选择 .kicad_sch 可将单页原理图与同名电路板关联。连接以电路板为准，忽略按页放置规则。项目提供网络类尺寸、精确分配和部分最小值。其他规则和缺失的叠层数据使用默认值。请核对各层厚度和表面处理。省略图形、铜层文字、泪滴、采购信息和物料清单及贴装排除设置。已保存的覆铜遵循 KiCad 规则。制造前请检查间距和连接。",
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
