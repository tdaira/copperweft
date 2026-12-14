//! Simplified Chinese for `copperweft-edit` and `copperweft-drc`.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    ("Undo: {label}", "撤销：{label}"),
    ("Lock", "锁定"),
    ("Unlock", "解锁"),
    ("The segment to move was not found", "未找到要移动的线段"),
    (
        "A locked track cannot be moved (unlock it first)",
        "已锁定的走线无法移动（请先解锁）",
    ),
    (
        "It cannot be moved that far (it would pass a connection on the way, or the segment would flip over)",
        "无法移动那么远（会越过途中的连接点，或使线段翻转）",
    ),
    ("{item} is inside {keepout}", "{item} 位于 {keepout} 内"),
    (
        "{a} and {b} are closer than {clearance}",
        "{a} 与 {b} 的间距小于 {clearance}",
    ),
    (
        "{item}: annular ring {annular} is below the minimum {limit}",
        "{item}：孔环 {annular} 小于最小值 {limit}",
    ),
    (
        "{item}: drill diameter {drill} is below the minimum {limit}",
        "{item}：钻孔直径 {drill} 小于最小值 {limit}",
    ),
    (
        "{item}: track width {width} is below the fabrication minimum {limit}",
        "{item}：线宽 {width} 小于制造最小值 {limit}",
    ),
    (
        "{a} and {b} are closer than the fabrication minimum {limit}",
        "{a} 与 {b} 的间距小于制造最小值 {limit}",
    ),
    (
        "The holes of {a} and {b} are {distance} apart, less than the minimum {limit}",
        "{a} 与 {b} 的孔间距为 {distance}，小于最小值 {limit}",
    ),
    (
        "{via} is drilled in the land of {pad}: the hole draws the solder away (move it off the land, or have the fab fill and cap it)",
        "{via} 钻在 {pad} 的焊盘内：孔会吸走焊锡（请移出焊盘，或要求板厂塞孔并盖帽电镀）",
    ),
    (
        "{item} is within {clearance} of the board edge",
        "{item} 距板边不足 {clearance}",
    ),
    (
        "{item} cannot be placed here (rule '{rule}')",
        "{item} 不能放置在此处（规则“{rule}”）",
    ),
    (
        "{item} is not connected to the other copper of net '{net}'",
        "{item} 未与网络“{net}”的其他铜相连",
    ),
];
