//! Simplified Chinese for `copperweft-circuit` and `copperweft-render`.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    (
        "Net {net} has only {count} pin(s)",
        "网络 {net} 只有 {count} 个引脚",
    ),
    (
        "{pin} is a pad that symbol {symbol} does not have",
        "{pin} 是符号 {symbol} 中不存在的焊盘",
    ),
    (
        "Net {net} has {count} driving pins",
        "网络 {net} 有 {count} 个驱动引脚",
    ),
    (
        "Net {net} has {count} pins that supply power",
        "网络 {net} 有 {count} 个电源输出引脚",
    ),
    (
        "A pin that must not be connected is on net {net}",
        "不可连接的引脚接在了网络 {net} 上",
    ),
    (
        "Net {net} has only power-receiving pins and no source",
        "网络 {net} 只有电源输入引脚，没有电源来源",
    ),
    (
        "Net {net} has only inputs and no pin that drives it",
        "网络 {net} 只有输入，没有驱动它的引脚",
    ),
    (
        "Power and GND are drawn as a symbol on each pin, not as wires",
        "电源和 GND 以各引脚上的符号表示，不绘制导线",
    ),
    (
        "A net with 4 or more pins is drawn with name labels, not wires",
        "有 4 个或更多引脚的网络以网络标签表示，不绘制导线",
    ),
    (
        "No branch can reach the third pin (the way out of the pin is blocked; clear it and the wire appears)",
        "无法将分支连到第三个引脚（引脚出口被挡住；清出空间后即可显示导线）",
    ),
    (
        "The net has a pin of a component that is not on the sheet",
        "该网络包含不在图纸上的元件的引脚",
    ),
    (
        "A connection across blocks (frames) is drawn with name labels, not wires",
        "跨功能块（框）的连接以网络标签表示，不绘制导线",
    ),
    (
        "The way out of a pin is blocked, so no wire can pass (clear the way out of the pin and the wire appears)",
        "引脚出口被挡住，导线无法通过（清出引脚出口处的空间后即可显示导线）",
    ),
];
