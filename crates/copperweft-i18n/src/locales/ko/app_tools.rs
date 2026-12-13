//! Korean for the autoroute proposal and the schematic editor.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    ("The board is empty", "기판이 비어 있습니다"),
    ("Autoroute", "자동 배선"),
    ("Select", "선택"),
    ("Wire", "와이어"),
    ("not connected to anything", "연결 없음"),
    ("{pin} ({name}) — {net}", "{pin} ({name}) — {net}"),
    (
        "Editing is not possible while the AI is working",
        "AI가 작업하는 동안에는 편집할 수 없습니다",
    ),
    ("Cannot change: {why}", "변경할 수 없습니다: {why}"),
    (
        ". Connected (labels with the same name), but no wire is drawn: {why}",
        ". 연결되어 있지만(같은 이름의 라벨) 와이어는 그리지 않았습니다: {why}",
    ),
    (
        "That is the same pin. Click a different pin",
        "같은 핀입니다. 다른 핀을 클릭하십시오",
    ),
    ("Connect {from} and {to}", "{from}와(과) {to} 연결"),
    (
        "Already connected ({name})",
        "이미 연결되어 있습니다 ({name})",
    ),
    (
        "Connected {from} and {to} (new net {name}){note}",
        "{from}와(과) {to}을(를) 연결했습니다 (새 네트 {name}){note}",
    ),
    (
        "Connected {pin} to {name}{note}",
        "{pin}을(를) {name}에 연결했습니다{note}",
    ),
    (
        "Cannot merge {keep} and {gone}: both have tracks you routed, or zones, on the board. Remove one of them on the layout page first",
        "{keep}와(과) {gone}을(를) 병합할 수 없습니다: 양쪽 모두 기판에 직접 배선한 트랙이나 영역이 있습니다. 먼저 레이아웃 화면에서 한쪽을 제거하십시오",
    ),
    (
        "Merged {gone} into {keep} (Ctrl+Z if that is wrong){note}",
        "{gone}을(를) {keep}에 병합했습니다 (잘못되었다면 Ctrl+Z){note}",
    ),
    (
        "{pin} is not connected to anything",
        "{pin}은(는) 어디에도 연결되어 있지 않습니다",
    ),
    (
        "Disconnect {pin} from {name}",
        "{pin}을(를) {name}에서 연결 해제",
    ),
    (
        "Disconnected {pin} from {name}",
        "{pin}을(를) {name}에서 연결 해제했습니다",
    ),
    (
        "Remove {references} from the circuit",
        "{references}을(를) 회로에서 제거",
    ),
    (
        "Removed {references} from the circuit (also gone from the board; Ctrl+Z if that is wrong)",
        "{references}을(를) 회로에서 제거했습니다 (기판에서도 삭제됩니다. 잘못되었다면 Ctrl+Z)",
    ),
    ("The value is unchanged", "값이 변경되지 않았습니다"),
    (
        "Set the value of {reference} to {value}",
        "{reference}의 값을 {value}(으)로 설정",
    ),
    (
        "Changed the value of {reference} to {value}",
        "{reference}의 값을 {value}(으)로 변경했습니다",
    ),
    (
        "Save under a name first (the library is kept beside the project)",
        "먼저 이름을 지정하여 저장하십시오 (라이브러리는 프로젝트 옆에 보관됩니다)",
    ),
    ("Library {path}: {why}", "라이브러리 {path}: {why}"),
    (
        "Part {mpn} is not in the library",
        "부품 {mpn}이(가) 라이브러리에 없습니다",
    ),
    (
        "Add {reference} ({mpn}) to the circuit",
        "{reference} ({mpn})을(를) 회로에 추가",
    ),
    (
        "Added {reference} ({mpn}). Connect its pins with the wire tool (W)",
        "{reference} ({mpn})을(를) 추가했습니다. 와이어 도구(W)로 핀을 연결하십시오",
    ),
    ("Undid: moving {reference}", "실행 취소됨: {reference} 이동"),
    ("Nothing to undo", "실행 취소할 작업이 없습니다"),
    ("Undid: {label}", "실행 취소됨: {label}"),
    ("Redid: moving {reference}", "다시 실행됨: {reference} 이동"),
    ("Nothing to redo", "다시 실행할 작업이 없습니다"),
    ("Redid: {label}", "다시 실행됨: {label}"),
    (
        "Nothing is selected to delete (click a component or a pin)",
        "삭제할 항목이 선택되지 않았습니다 (부품이나 핀을 클릭하십시오)",
    ),
    (
        "Select: click a component to select it, drag to move it. Click a pin to see what it connects to",
        "선택: 부품을 클릭하여 선택하고 드래그하여 이동합니다. 핀을 클릭하면 연결 대상을 확인할 수 있습니다",
    ),
    (
        "Wire: click the two pins to connect, one after the other (Esc to cancel)",
        "와이어: 연결할 두 핀을 차례로 클릭하십시오 (Esc로 취소)",
    ),
    (
        "From {pin}. Click the pin to connect it to (Esc to cancel)",
        "{pin}에서 시작합니다. 연결할 대상 핀을 클릭하십시오 (Esc로 취소)",
    ),
    (
        "Cancelled. Click on a pin",
        "취소했습니다. 핀 위를 클릭하십시오",
    ),
    (
        "Click on a pin (a pin is the short line coming out of a component)",
        "핀 위를 클릭하십시오 (핀은 부품에서 나온 짧은 선입니다)",
    ),
    ("Pin {pin}", "핀 {pin}"),
    ("Disconnect from net", "네트에서 연결 해제"),
    (
        "Disconnect this pin from the net it is connected to (Del)",
        "이 핀을 연결된 네트에서 해제합니다 (Del)",
    ),
    (
        "To connect it, click this pin and the pin to connect it to with the wire tool (W).",
        "연결하려면 와이어 도구(W)로 이 핀과 연결할 대상 핀을 클릭하십시오.",
    ),
    (
        "{others} more selected. The one shown is the first.",
        "그 밖에 {others}개가 선택되어 있습니다. 표시된 것은 첫 번째 항목입니다.",
    ),
    ("{role} · {count} pins", "{role} · 핀 {count}개"),
    ("Net {name}", "네트 {name}"),
    (
        "Change its role in the \"Nets\" tab.",
        "역할은 “네트” 탭에서 변경합니다.",
    ),
    ("Nothing selected", "선택 항목 없음"),
    (
        "Click a component to change its value, or a pin to see what it connects to. Connect with the wire tool (W); add components in the \"Components\" tab. Anything about the schematic as a whole is in the \"Overview\" tab.",
        "부품을 클릭하면 값을 변경할 수 있고, 핀을 클릭하면 연결 대상을 확인할 수 있습니다. 연결은 와이어 도구(W)로, 부품 추가는 “부품” 탭에서 합니다. 회로도 전체에 관한 내용은 “개요” 탭에 있습니다.",
    ),
    ("What the circuit contains", "회로 내용"),
    ("Components", "부품"),
    ("Nets", "네트"),
    ("On the schematic", "회로도에 배치됨"),
    ("Arrangement", "배열"),
    (
        "Arranged automatically by functional block. Components you have moved stay where they are.",
        "기능 블록별로 자동 배열합니다. 직접 이동한 부품은 그대로 둡니다.",
    ),
    ("Rearrange the schematic", "회로도 재배열"),
    (
        "Rearrange automatically. Components you have moved stay where they are",
        "자동으로 재배열합니다. 직접 이동한 부품은 그대로 둡니다",
    ),
    ("Rearranged the schematic", "회로도를 재배열했습니다"),
    ("Component {reference}", "부품 {reference}"),
    ("Value (e.g. 100nF)", "값 (예: 100nF)"),
    ("Change value", "값 변경"),
    ("Remove from circuit", "회로에서 제거"),
    (
        "Remove this component from the circuit. It is removed from the board too (Del)",
        "이 부품을 회로에서 제거합니다. 기판에서도 제거됩니다 (Del)",
    ),
    ("Pins and connections", "핀 및 연결"),
    ("{count} pins", "핀 {count}개"),
    (
        "Add to the circuit from the library",
        "라이브러리에서 회로에 추가",
    ),
    ("{count} parts", "부품 {count}개"),
    (
        "Filter by part number or description",
        "부품 번호 또는 설명으로 필터",
    ),
    ("Reload", "다시 불러오기"),
    (
        "Reload the library (library/ beside the project)",
        "라이브러리(프로젝트 옆의 library/)를 다시 불러옵니다",
    ),
    (
        "The library has no parts. Add some with \"Import a KiCad part\" below, or ask the AI.",
        "라이브러리에 부품이 없습니다. 아래의 “KiCad 부품 가져오기”로 추가하거나 AI에게 요청하십시오.",
    ),
    ("No part matches.", "일치하는 부품이 없습니다."),
    ("Add to the schematic", "회로도에 추가"),
    (
        "Select a part from the list above",
        "위 목록에서 부품을 선택하십시오",
    ),
    (
        "Placed at the centre of the view. Then drag it into place and connect its pins with the wire tool",
        "화면 중앙에 배치됩니다. 그런 다음 드래그하여 제자리로 옮기고 와이어 도구로 핀을 연결하십시오",
    ),
];
