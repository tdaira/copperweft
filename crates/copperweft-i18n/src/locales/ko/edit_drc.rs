//! Korean for `copperweft-edit` and `copperweft-drc`.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    ("Undo: {label}", "실행 취소: {label}"),
    ("Lock", "잠금"),
    ("Unlock", "잠금 해제"),
    (
        "The segment to move was not found",
        "이동할 세그먼트를 찾을 수 없습니다",
    ),
    (
        "A locked track cannot be moved (unlock it first)",
        "잠긴 트랙은 이동할 수 없습니다 (먼저 잠금을 해제하십시오)",
    ),
    (
        "It cannot be moved that far (it would pass a connection on the way, or the segment would flip over)",
        "그렇게 멀리 이동할 수 없습니다 (도중의 연결점을 지나치거나 세그먼트가 뒤집힙니다)",
    ),
    (
        "{item} is inside {keepout}",
        "{item}이(가) {keepout} 안에 있습니다",
    ),
    (
        "{a} and {b} are closer than {clearance}",
        "{a}와(과) {b}의 간격이 {clearance} 미만입니다",
    ),
    (
        "{item}: annular ring {annular} is below the minimum {limit}",
        "{item}: 환형 링 {annular}이(가) 최솟값 {limit}보다 작습니다",
    ),
    (
        "{item}: drill diameter {drill} is below the minimum {limit}",
        "{item}: 드릴 지름 {drill}이(가) 최솟값 {limit}보다 작습니다",
    ),
    (
        "{item}: track width {width} is below the fabrication minimum {limit}",
        "{item}: 트랙 폭 {width}이(가) 제조 최솟값 {limit}보다 작습니다",
    ),
    (
        "{a} and {b} are closer than the fabrication minimum {limit}",
        "{a}와(과) {b}의 간격이 제조 최솟값 {limit} 미만입니다",
    ),
    (
        "The holes of {a} and {b} are {distance} apart, less than the minimum {limit}",
        "{a}와(과) {b}의 홀 간격 {distance}이(가) 최솟값 {limit}보다 작습니다",
    ),
    (
        "{via} is drilled in the land of {pad}: the hole draws the solder away (move it off the land, or have the fab fill and cap it)",
        "{via}가 {pad}의 랜드 안에 뚫려 있습니다. 구멍이 땜납을 빨아들입니다(랜드 밖으로 옮기거나 제조사에 충전·캡 도금을 지정하세요)",
    ),
    (
        "{item} is within {clearance} of the board edge",
        "{item}이(가) 기판 가장자리에서 {clearance} 이내에 있습니다",
    ),
    (
        "{item} cannot be placed here (rule '{rule}')",
        "{item}은(는) 여기에 배치할 수 없습니다 (규칙 '{rule}')",
    ),
    (
        "{item} is not connected to the other copper of net '{net}'",
        "{item}이(가) 네트 '{net}'의 다른 동박과 연결되어 있지 않습니다",
    ),
];
