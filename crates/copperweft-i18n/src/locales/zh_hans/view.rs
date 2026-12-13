//! Simplified Chinese for `copperweft-view`.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    (
        "A via cannot be placed inside keepout \"{name}\"",
        "过孔不能放置在禁布区“{name}”内",
    ),
    ("Change layer", "切换层"),
    ("Route a track", "布线"),
    ("Set the board outline", "设置板框"),
    ("Draw a keepout", "绘制禁布区"),
    ("Draw a zone", "绘制敷铜"),
    ("Move components", "移动元件"),
    ("Move a track segment", "移动走线线段"),
    (
        "{count} locked tracks and vias were made to follow too (their shape changed; press Ctrl+Z if that is wrong)",
        "已锁定的走线和过孔（共 {count} 个）也随之移动（形状已改变；如有误请按 Ctrl+Z）",
    ),
    ("Place a component", "放置元件"),
    ("Delete components", "删除元件"),
    ("Delete", "删除"),
    ("Zone net", "敷铜的网络"),
    ("Delete a keepout", "删除禁布区"),
    ("Net role", "网络用途"),
    ("Rotate components", "旋转元件"),
    ("Flip components", "翻转元件"),
    ("Component value and part number", "元件的值和型号"),
    ("Create a net", "创建网络"),
    ("Connect a pad", "连接焊盘"),
    (
        "A track cannot be routed into keepout \"{name}\"",
        "走线不能布入禁布区“{name}”",
    ),
    ("unnamed", "未命名"),
];
