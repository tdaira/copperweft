//! Korean for `copperweft-io-kicad` and `copperweft-place`.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    (
        "Board only. Default rules and stackup. Drawings, copper text, teardrops, zone fills, sourcing and BOM/placement exclusions are omitted. Refill zones and check connectivity before fabrication.",
        "기판만 가져오며 기본 규칙과 적층 구조를 사용합니다. 도면, 구리층 텍스트, 티어드롭, 영역 채우기, 조달 정보 및 BOM/배치 제외 설정는 생략합니다. 제조 전에 영역을 다시 채우고 연결을 확인하세요.",
    ),
    (
        "Import a KiCad board into a new project. Save changes first.",
        "KiCad 기판을 새 프로젝트로 가져옵니다. 먼저 변경 사항을 저장하세요.",
    ),
    (
        "Cannot represent the slot drill {width}×{height} of pad {pad}",
        "패드 {pad}의 슬롯 홀 {width}×{height}을(를) 표현할 수 없습니다",
    ),
    (
        "The custom shape of pad {pad} is split into {pieces} islands",
        "패드 {pad}의 사용자 정의 모양이 {pieces}개의 섬으로 나뉘어 있습니다",
    ),
    (
        "Cannot represent the zone connection setting {setting} of pad {pad}",
        "패드 {pad}의 영역 연결 설정 {setting}을(를) 표현할 수 없습니다",
    ),
    (
        "Cannot represent the attribute {attribute} of pad {pad}",
        "패드 {pad}의 속성 {attribute}을(를) 표현할 수 없습니다",
    ),
];
