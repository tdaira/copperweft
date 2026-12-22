//! Korean for the application's core files.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    ("{path} does not exist", "{path}이(가) 없습니다"),
    ("Opened the demo board", "데모 기판을 열었습니다"),
    ("Opened {path}", "{path}을(를) 열었습니다"),
    (
        "{status} ({count} footprints differ from the library)",
        "{status} (라이브러리와 다른 풋프린트 {count}개)",
    ),
    ("Could not open {path}", "{path}을(를) 열 수 없습니다"),
    (
        "{path} is not a Copperweft project. Starting with an empty board",
        "{path}은(는) Copperweft 프로젝트가 아닙니다. 빈 기판으로 시작합니다",
    ),
    (
        "Creating a new project at {path}",
        "{path}에 새 프로젝트를 만듭니다",
    ),
    ("New board", "새 기판"),
    (
        "Nothing to route ({failed} could not be routed)",
        "배선할 것이 없습니다 (배선하지 못한 연결 {failed}개)",
    ),
    ("Proposal: {count} changes", "제안: 변경 {count}건"),
    ("Cannot route: {why}", "배선할 수 없습니다: {why}"),
    (
        "the routing grid's pitch is zero or negative",
        "배선 그리드의 간격이 0 이하입니다",
    ),
    (
        "there is no area or no layer to route on",
        "배선할 영역이나 층이 없습니다",
    ),
    (
        "the routing grid is too large ({nodes} cells); use a coarser pitch",
        "배선 그리드가 너무 큽니다({nodes}칸). 간격을 더 넓게 하세요",
    ),
    ("Accepted {count} changes", "변경 {count}건을 수락했습니다"),
    (
        "Accepted {count} changes (refilled {filled} zones)",
        "변경 {count}건을 수락했습니다 (영역 {filled}개를 다시 채움)",
    ),
    ("Cannot accept: {why}", "수락할 수 없습니다: {why}"),
    ("No symbol", "심볼 없음"),
    (
        "Enter where the symbols are (the place that holds `.kicad_sym`)",
        "심볼이 있는 위치를 입력하십시오 (`.kicad_sym` 파일이 있는 곳)",
    ),
    (
        "No `.kicad_sym` in {path}",
        "{path}에 `.kicad_sym` 파일이 없습니다",
    ),
    (
        "{path} had no symbol matching this board's part numbers",
        "{path}에 이 기판의 부품 번호와 일치하는 심볼이 없습니다",
    ),
    ("Imported {count} symbols", "심볼 {count}개를 가져왔습니다"),
    (
        "Cannot run ERC without symbols. Import them first",
        "심볼이 없어 ERC를 실행할 수 없습니다. 먼저 심볼을 가져오십시오",
    ),
    (
        "ERC: {errors} errors / {warnings} warnings ({checked} nets decided, {skipped} undecided)",
        "ERC: 오류 {errors} / 경고 {warnings} (판정한 네트 {checked}개, 미판정 {skipped}개)",
    ),
    (
        "DRC could not run to the end",
        "DRC를 끝까지 실행하지 못했습니다",
    ),
    ("Enter a name to save under", "저장할 이름을 입력하십시오"),
    (
        "Cannot save: someone else is writing and the turn to write has not come. Wait a little, read again, and retry",
        "저장할 수 없습니다: 다른 쪽에서 쓰는 중이어서 쓸 차례가 오지 않았습니다. 잠시 기다렸다가 다시 읽은 뒤 재시도하십시오",
    ),
    (
        "Cannot save: someone else rewrote the project between reading and writing (revision {from} → {to}, {by}). Read the current state again (status, board placement and so on) and retry",
        "저장할 수 없습니다: 읽은 뒤 쓰기 전에 다른 쪽에서 프로젝트를 수정했습니다 (리비전 {from} → {to}, {by}). 현재 상태(status, board placement 등)를 다시 읽은 뒤 재시도하십시오",
    ),
    ("Saved to {path}", "{path}에 저장했습니다"),
    ("Cannot save: {why}", "저장할 수 없습니다: {why}"),
    ("Save as", "다른 이름으로 저장"),
    (
        "A project is created as a folder. A relative name is a path from where the program was started.",
        "프로젝트는 폴더로 만들어집니다. 상대 이름은 프로그램을 시작한 위치를 기준으로 한 경로입니다.",
    ),
    ("Save", "저장"),
    ("Cancel", "취소"),
    ("Cancelled saving", "저장을 취소했습니다"),
    (
        "Choose where to save the project (a .cwft folder is created)",
        "프로젝트를 저장할 위치 선택 (.cwft 폴더가 만들어집니다)",
    ),
    (
        "Cannot copy the project to {path}: {why}",
        "프로젝트를 {path}(으)로 복사할 수 없습니다: {why}",
    ),
    (
        "Choose a project (a .cwft folder) — unsaved changes will be discarded",
        "프로젝트(.cwft 폴더)를 선택하십시오 — 저장하지 않은 변경 사항은 버려집니다",
    ),
    (
        "Choose a project (a .cwft folder)",
        "프로젝트(.cwft 폴더)를 선택하십시오",
    ),
    ("Cancelled opening", "열기를 취소했습니다"),
    (
        "{name} is not a Copperweft project",
        "{name}은(는) Copperweft 프로젝트가 아닙니다",
    ),
    ("Start a new board", "새 기판 시작"),
    (
        "There are unsaved changes. Discard them and start a new board?",
        "저장하지 않은 변경 사항이 있습니다. 버리고 새 기판을 시작하시겠습니까?",
    ),
    ("Discard and start", "버리고 시작"),
    (
        "Components on the schematic cannot be deleted here. Remove them on the schematic page: {references}",
        "회로도에 있는 부품은 여기서 삭제할 수 없습니다. 회로도 페이지에서 제거하세요: {references}",
    ),
    (
        "There are unsaved changes. Save them before closing?",
        "저장하지 않은 변경 사항이 있습니다. 닫기 전에 저장하시겠습니까?",
    ),
    ("Save and close", "저장하고 닫기"),
    ("Discard and close", "버리고 닫기"),
    ("This cannot be undone.", "이 작업은 취소할 수 없습니다."),
    ("Discard and revert", "버리고 되돌리기"),
    (
        "{reference} is marked DNP",
        "{reference}: DNP로 표시했습니다",
    ),
    (
        "{reference} is no longer marked DNP",
        "{reference}: DNP 표시를 해제했습니다",
    ),
    (
        "The Del key does not delete components. Use the delete button",
        "Del 키로는 부품이 삭제되지 않습니다. 삭제 버튼을 사용하세요",
    ),
    ("Open a project", "프로젝트 열기"),
    (
        "Enter the path to the project folder (.cwft). A relative path starts from where the program was started.",
        "프로젝트 폴더(.cwft)의 경로를 입력하십시오. 상대 경로는 프로그램을 시작한 위치를 기준으로 합니다.",
    ),
    (
        "Unsaved changes will be discarded",
        "저장하지 않은 변경 사항은 버려집니다",
    ),
    ("Open", "열기"),
    (
        "The name to save under is empty",
        "저장할 이름이 비어 있습니다",
    ),
    (
        "{path} already exists and is not a Copperweft project. Use another name",
        "{path}이(가) 이미 있으며 Copperweft 프로젝트가 아닙니다. 다른 이름을 사용하십시오",
    ),
    ("Clearance", "이격 거리"),
    ("Keepout", "금지 영역"),
    ("Board edge", "기판 가장자리"),
    ("Fab minimum track width", "제조 한계 배선 폭"),
    ("Fab minimum clearance", "제조 한계 간격"),
    ("{label} violations: {count}", "{label} 위반: {count}건"),
    ("No board outline", "기판 외곽선이 없음"),
    (
        "{violations}. Fix them before exporting",
        "{violations}. 내보내기 전에 수정하십시오",
    ),
    (", ", ","),
    (
        "Wrote {count} files to {dir}",
        "{dir}에 파일 {count}개를 내보냈습니다",
    ),
    ("Cannot export: {why}", "내보낼 수 없습니다: {why}"),
    (
        "Choose the folder for the fabrication files (it is created if it does not exist)",
        "제조 파일을 넣을 폴더 선택 (없으면 만들어집니다)",
    ),
    ("Cancelled exporting", "내보내기를 취소했습니다"),
    (
        "{path} is a file, not a folder",
        "{path}은(는) 폴더가 아니라 파일입니다",
    ),
    (
        "Enter the board outline's width and height in mm",
        "기판 외곽선의 폭과 높이를 mm 단위로 입력하십시오",
    ),
    (
        "The board outline's width and height must be greater than 0",
        "기판 외곽선의 폭과 높이는 0보다 커야 합니다",
    ),
    (
        "Set the board outline to {width} × {height} mm",
        "기판 외곽선을 {width} × {height} mm로 설정했습니다",
    ),
    ("L{layer}  Tracks {tracks}", "L{layer}  트랙 {tracks}"),
    (" / Zones {nets}", " / 영역 {nets}"),
    ("No net is selected", "선택된 네트가 없습니다"),
    (
        "Set {net} to \"{role}\"",
        "{net}의 역할을 “{role}”(으)로 설정했습니다",
    ),
    ("No component is selected", "선택된 부품이 없습니다"),
    ("Nothing changed", "변경된 내용이 없습니다"),
    (
        "Set value \"{value}\" and part number \"{mpn}\"",
        "값 “{value}”, 부품 번호 “{mpn}”을(를) 설정했습니다",
    ),
    (
        "Select 2 nets to make a pair that may be joined",
        "연결을 허용할 쌍으로 만들 네트 2개를 선택하십시오",
    ),
    (
        "A net cannot be tied to itself",
        "네트를 자기 자신과 묶을 수 없습니다",
    ),
    (
        "{a} and {b} are already a pair that may be joined",
        "{a}와(과) {b}은(는) 이미 연결이 허용된 쌍입니다",
    ),
    (
        "Made {a} and {b} a pair that may be joined",
        "{a}와(과) {b}을(를) 연결이 허용된 쌍으로 만들었습니다",
    ),
    (
        "Placed {reference}. Drag to move it",
        "{reference}을(를) 배치했습니다. 드래그하여 이동할 수 있습니다",
    ),
    (
        "Deleted {count} objects (Ctrl+Z brings them back)",
        "{count}개를 삭제했습니다 (Ctrl+Z로 되돌릴 수 있음)",
    ),
    (
        "Refilled {filled} zones",
        "영역 {filled}개를 다시 채웠습니다",
    ),
    ("Cancelled", "취소했습니다"),
    ("Box-selected: {count} objects", "상자 선택: {count}개"),
    ("Schematic", "회로도"),
    ("Layout", "레이아웃"),
    ("Unrouted {count}", "미배선 {count}"),
    (
        "Press X to switch. The selected component stays selected on the other page",
        "X 키로 전환합니다. 선택한 부품은 다른 화면에서도 선택된 상태로 유지됩니다",
    ),
    ("Page: {page}", "화면: {page}"),
    (
        "There is no schematic yet. Give an instruction in \"AI\" below, or add parts from the \"Components\" tab",
        "아직 회로도가 없습니다. 아래의 “AI”에서 지시하거나 “부품” 탭에서 부품을 추가하십시오",
    ),
    (
        "Moved {reference} (automatic rearrangement will not move it)",
        "{reference}을(를) 이동했습니다 (자동 재배열에서는 이동되지 않음)",
    ),
    (
        "Editing is locked while the AI is working",
        "AI가 작업하는 동안에는 편집이 잠깁니다",
    ),
    ("Net {net} ({pins} pins)", "네트 {net} (핀 {pins}개)"),
    (
        "Wire: press the pin to connect · S returns to select",
        "와이어: 연결할 핀 클릭 · S: 선택으로 돌아가기",
    ),
    (
        "Press the pin to connect to · Esc / right click cancels",
        "연결할 대상 핀 클릭 · Esc / 오른쪽 클릭: 취소",
    ),
    (
        "Click to select · Drag to move a component · R rotates · Del removes · W wires · Right drag pans the view",
        "클릭: 선택 · 드래그: 부품 이동 · R: 회전 · Del: 제거 · W: 와이어 · 오른쪽 드래그: 화면 이동",
    ),
    (
        "AI is working — editing is locked (looking and zooming still work)",
        "AI 작업 중 — 편집이 잠겨 있습니다 (보기와 확대/축소는 가능)",
    ),
    (
        "The project was rewritten elsewhere ({by}). Saving will overwrite it with what is here",
        "프로젝트가 다른 곳에서 수정되었습니다 ({by}). 저장하면 현재 내용으로 덮어씁니다",
    ),
    ("Loaded: {by}", "불러왔습니다: {by}"),
    (
        "Editing is locked while the AI is working. The last action was undone",
        "AI가 작업하는 동안에는 편집이 잠깁니다. 방금 한 작업은 실행 취소되었습니다",
    ),
    ("Chip 0402", "칩 0402"),
    ("Chip 0603", "칩 0603"),
    ("Chip 0805", "칩 0805"),
    ("Chip 1206", "칩 1206"),
    ("Pin header 1x4", "핀 헤더 1x4"),
    ("Language", "언어"),
    ("Language: {name}", "언어: {name}"),
    // The 3D preview (`view3d.rs`)
    ("3D", "3D"),
    (
        "The board as it will be made: solder mask, silkscreen and component bodies. Nothing can be edited here",
        "제작될 기판의 모습: 솔더 마스크, 실크스크린, 부품 외형. 여기서는 편집할 수 없음",
    ),
    (
        "Draw the board outline on the layout page to see the board in 3D",
        "레이아웃 페이지에서 기판 외곽선을 그리면 기판을 3D로 볼 수 있음",
    ),
    ("Top", "윗면"),
    (
        "Look at the top of the board, straight on",
        "기판 윗면을 정면에서 보기",
    ),
    ("Bottom", "아랫면"),
    (
        "Look at the bottom of the board, turned over top to bottom",
        "기판 아랫면 보기(위아래로 뒤집음)",
    ),
    ("Whole board", "기판 전체"),
    (
        "Bring the whole board back into view (F, or double-click)",
        "기판 전체가 보이도록 되돌리기(F 또는 더블 클릭)",
    ),
    (
        "Parts are drawn from the 3D models their footprints refer to",
        "부품은 풋프린트가 참조하는 3D 모델로 그림",
    ),
    (
        "{count} parts have no 3D model to show: their bodies are sized from the pads",
        "부품 {count}개는 표시할 3D 모델이 없음: 외형은 패드에서 정한 크기",
    ),
    ("Unplaced {count}", "미배치 {count}"),
    (
        "Components not placed yet: still piled at the origin, or outside the board outline",
        "아직 배치하지 않은 부품 수 (원점에 겹쳐 있거나 보드 외곽선 밖에 있음)",
    ),
    (
        "Component bodies are approximate: sized from the pads, not from the parts",
        "부품 외형은 근사치: 실제 부품이 아니라 패드에서 정한 크기",
    ),
    (
        "Drag to turn the board · right-drag to move it · scroll to zoom",
        "드래그로 기판 회전 · 오른쪽 드래그로 이동 · 스크롤로 확대/축소",
    ),
];
