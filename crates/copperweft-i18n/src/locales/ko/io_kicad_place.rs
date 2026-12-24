//! Korean for `copperweft-io-kicad` and `copperweft-place`.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    (
        "Opening the imported project…",
        "가져온 프로젝트를 여는 중…",
    ),
    (
        "Courtyards converted to bounding boxes",
        "부품 코트야드를 경계 사각형으로 변환",
    ),
    ("KiCad compatibility check", "KiCad 호환성 검사"),
    (
        "Resolve errors before importing.",
        "오류를 해결한 후 가져오세요.",
    ),
    (
        "I accept the listed omissions.",
        "나열된 정보 누락에 동의합니다.",
    ),
    ("Copy report", "보고서 복사"),
    ("Import KiCad project", "KiCad 프로젝트 가져오기"),
    (
        "Import report saved in kicad-import.json",
        "kicad-import.json에 보고서 저장됨",
    ),
    (
        "Project rules (estimate) {errors} · Copperweft DRC {total} · Unrouted {open}",
        "프로젝트 규칙(추정) {errors} · Copperweft DRC {total} · 미배선 {open}",
    ),
    ("Project estimate unavailable", "프로젝트 추정 결과 없음"),
    (
        "Components {parts} · Nets {nets} · Tracks {tracks} · Vias {vias}",
        "부품 {parts} · 네트 {nets} · 배선 {tracks} · 비아 {vias}",
    ),
    ("Blocking errors", "차단 오류"),
    ("Omitted data", "누락되는 데이터"),
    ("Conversions and defaults", "변환 및 기본값"),
    ("Copperweft DRC", "Copperweft DRC"),
    (
        "Copperweft DRC errors {errors} · Unrouted {open}. KiCad DRC was not run.",
        "Copperweft DRC 오류 {errors} · 미배선 {open}. KiCad DRC는 실행하지 않았습니다.",
    ),
    ("Custom design rules omitted", "사용자 규칙 생략"),
    (
        "Unspecified finish uses HASL",
        "미지정 표면 처리에 HASL 사용",
    ),
    ("Dielectric plies combined", "절연층 병합"),
    ("Default dielectric permittivity", "기본 유전율"),
    ("Standard stackup used", "표준 적층 사용"),
    ("Arcs converted to polylines", "호를 꺾은선으로 변환"),
    (
        "Curved edges converted to polylines",
        "곡선 외곽을 꺾은선으로 변환",
    ),
    ("Copper text omitted", "구리층 텍스트 생략"),
    ("Drawings or groups omitted", "그림 및 그룹 생략"),
    ("Generated teardrops omitted", "티어드롭 생략"),
    ("Sheet placement rules omitted", "시트 배치 규칙 생략"),
    ("Zones split by layer", "층별 영역 분할"),
    ("BOM exclusions omitted", "BOM 제외 설정 생략"),
    ("Placement exclusions omitted", "실장 제외 설정 생략"),
    (
        "Custom footprint properties omitted",
        "풋프린트 추가 속성 생략",
    ),
    (
        "Schematic omitted in board-only mode",
        "기판 전용 모드에서 회로도 생략",
    ),
    ("Hierarchical sheets omitted", "계층 시트 생략"),
    (
        "Hierarchical sheets flattened into one sheet. Child drawings and wiring omitted",
        "계층 시트를 한 장으로 합치고 하위 시트의 도형과 배선 경로는 생략합니다.",
    ),
    (
        "Power or schematic-only symbols omitted",
        "전원 및 회로도 전용 기호 생략",
    ),
    (
        "Sheet labels, marks or drawings omitted",
        "라벨 및 도면 생략",
    ),
    (
        "Wire paths omitted. Connectivity comes from the PCB",
        "배선 경로 생략, 기판 연결 사용",
    ),
    ("Multiple units grouped by reference", "참조별 유닛 병합"),
    ("Copperweft rule defaults used", "Copperweft 기본 규칙 사용"),
    ("Board rules omitted", "기판 규칙 생략"),
    ("Net class fields omitted", "네트 클래스 필드 생략"),
    (
        "Project rules omitted in PCB-only mode",
        "PCB 단독 모드에서 프로젝트 규칙 생략",
    ),
    ("Unrouted connections", "미배선 연결"),
    (
        "Select .kicad_sch to link a schematic to its matching PCB. Connections come from the PCB. Sheet placement rules are omitted. Project files import class dimensions, exact assignments and selected minima. Other rules and missing stackup values use defaults. Verify layer thicknesses and finish. Drawings, copper text, teardrops, sourcing and BOM/placement exclusions are omitted. Cached fills use KiCad rules. Check clearances and connectivity before fabrication.",
        "회로도를 같은 이름의 기판과 연결하려면 .kicad_sch를 선택하세요. 연결은 기판을 따르며 시트별 배치 규칙은 생략합니다. 프로젝트에서 네트 클래스 치수, 정확히 일치하는 할당과 일부 최솟값을 읽고 나머지 규칙과 누락된 적층 정보에는 기본값을 사용합니다. 각 층의 두께와 표면 처리를 확인하세요. 도면, 구리층 텍스트, 티어드롭, 조달 정보 및 BOM/배치 제외 설정은 생략합니다. 저장된 채우기는 KiCad 규칙을 따릅니다. 제조 전에 간격과 연결을 확인하세요.",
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
