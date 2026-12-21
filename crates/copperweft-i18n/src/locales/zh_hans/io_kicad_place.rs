//! Simplified Chinese for `copperweft-io-kicad` and `copperweft-place`.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    (
        "Board only. Default rules and stackup. Drawings, copper text, teardrops, zone fills, sourcing and BOM/placement exclusions are omitted. Refill zones and check connectivity before fabrication.",
        "仅导入电路板，使用默认规则和叠层。忽略图形、铜层文字、泪滴、覆铜填充、采购信息和物料清单及贴装排除设置。制造前请重新填充并检查连接。",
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
