//! Japanese for `copperweft-library` and `copperweft-project`.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    (
        "Pad {pad} has no matching pin in the symbol",
        "パッド {pad} に対応する端子がシンボルにありません",
    ),
    (
        "Pin {pin} has no matching pad in the footprint",
        "端子 {pin} に対応するパッドがフットプリントにありません",
    ),
    (
        "Pin {pin} ({name}) has no matching pad in the footprint",
        "端子 {pin} ({name}) に対応するパッドがフットプリントにありません",
    ),
    (
        "There is no datasheet URL",
        "データシートの URL がありません",
    ),
    (
        "{by} authored this part from the datasheet, but no evidence (page or figure number) is recorded",
        "{by} がデータシートから起こした部品ですが、根拠（ページや図番）が書かれていません",
    ),
    (
        "The footprint has something that could not be read completely: {detail}",
        "フットプリントに読み切れないものがあります: {detail}",
    ),
    (
        "The contents of {reference} differ from the record (recorded {recorded}, actual {actual})",
        "{reference} の中身が記録と違う（記録 {recorded} / 実際 {actual}）",
    ),
];
