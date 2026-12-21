//! Korean for `copperweft-io-kicad` and `copperweft-place`.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    (
        "Select .kicad_sch to link a flat sheet to its matching PCB. Connections come from the PCB. Sheet placement rules are omitted. Project files import class dimensions, exact assignments and selected minima. Other rules and missing stackup values use defaults. Verify layer thicknesses and finish. Drawings, copper text, teardrops, sourcing and BOM/placement exclusions are omitted. Cached fills use KiCad rules. Check clearances and connectivity before fabrication.",
        "단일 시트를 같은 이름의 기판과 연결하려면 .kicad_sch를 선택하세요. 연결은 기판을 따르며 시트별 배치 규칙은 생략합니다. 프로젝트에서 네트 클래스 치수, 정확히 일치하는 할당과 일부 최솟값을 읽고 나머지 규칙과 누락된 적층 정보에는 기본값을 사용합니다. 각 층의 두께와 표면 처리를 확인하세요. 도면, 구리층 텍스트, 티어드롭, 조달 정보 및 BOM/배치 제외 설정은 생략합니다. 저장된 채우기는 KiCad 규칙을 따릅니다. 제조 전에 간격과 연결을 확인하세요.",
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
