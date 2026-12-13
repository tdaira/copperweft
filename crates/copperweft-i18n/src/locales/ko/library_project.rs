//! Korean for `copperweft-library` and `copperweft-project`.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    (
        "Pad {pad} has no matching pin in the symbol",
        "패드 {pad}에 대응하는 핀이 심볼에 없습니다",
    ),
    (
        "Pin {pin} has no matching pad in the footprint",
        "핀 {pin}에 대응하는 패드가 풋프린트에 없습니다",
    ),
    (
        "Pin {pin} ({name}) has no matching pad in the footprint",
        "핀 {pin} ({name})에 대응하는 패드가 풋프린트에 없습니다",
    ),
    ("There is no datasheet URL", "데이터시트 URL이 없습니다"),
    (
        "{by} authored this part from the datasheet, but no evidence (page or figure number) is recorded",
        "{by}이(가) 데이터시트를 바탕으로 작성한 부품이지만 근거(페이지 또는 그림 번호)가 기록되어 있지 않습니다",
    ),
    (
        "The footprint has something that could not be read completely: {detail}",
        "풋프린트에 완전히 읽지 못한 항목이 있습니다: {detail}",
    ),
    (
        "The contents of {reference} differ from the record (recorded {recorded}, actual {actual})",
        "{reference}의 내용이 기록과 다릅니다 (기록 {recorded}, 실제 {actual})",
    ),
];
