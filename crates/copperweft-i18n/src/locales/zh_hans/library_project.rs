//! Simplified Chinese for `copperweft-library` and `copperweft-project`.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    (
        "Pad {pad} has no matching pin in the symbol",
        "焊盘 {pad} 在符号中没有对应的引脚",
    ),
    (
        "Pin {pin} has no matching pad in the footprint",
        "引脚 {pin} 在封装中没有对应的焊盘",
    ),
    (
        "Pin {pin} ({name}) has no matching pad in the footprint",
        "引脚 {pin}（{name}）在封装中没有对应的焊盘",
    ),
    ("There is no datasheet URL", "没有数据手册 URL"),
    (
        "{by} authored this part from the datasheet, but no evidence (page or figure number) is recorded",
        "此元件由 {by} 根据数据手册创建，但未记录依据（页码或图号）",
    ),
    (
        "The footprint has something that could not be read completely: {detail}",
        "封装中有未能完整读取的内容：{detail}",
    ),
    (
        "The contents of {reference} differ from the record (recorded {recorded}, actual {actual})",
        "{reference} 的内容与记录不符（记录为 {recorded}，实际为 {actual}）",
    ),
];
