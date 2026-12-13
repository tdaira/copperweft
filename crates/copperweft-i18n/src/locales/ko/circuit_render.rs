//! Korean for `copperweft-circuit` and `copperweft-render`.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    (
        "Net {net} has only {count} pin(s)",
        "네트 {net}에 핀이 {count}개뿐입니다",
    ),
    (
        "{pin} is a pad that symbol {symbol} does not have",
        "{pin}은(는) 심볼 {symbol}에 없는 패드입니다",
    ),
    (
        "Net {net} has {count} driving pins",
        "네트 {net}에 구동 핀이 {count}개 있습니다",
    ),
    (
        "Net {net} has {count} pins that supply power",
        "네트 {net}에 전원을 공급하는 핀이 {count}개 있습니다",
    ),
    (
        "A pin that must not be connected is on net {net}",
        "연결하면 안 되는 핀이 네트 {net}에 연결되어 있습니다",
    ),
    (
        "Net {net} has only power-receiving pins and no source",
        "네트 {net}에 전원을 받는 핀만 있고 공급원이 없습니다",
    ),
    (
        "Net {net} has only inputs and no pin that drives it",
        "네트 {net}에 입력만 있고 구동하는 핀이 없습니다",
    ),
    (
        "Power and GND are drawn as a symbol on each pin, not as wires",
        "전원과 GND는 와이어가 아니라 핀마다 기호로 그립니다",
    ),
    (
        "A net with 4 or more pins is drawn with name labels, not wires",
        "핀이 4개 이상인 네트는 와이어가 아니라 이름 라벨로 그립니다",
    ),
    (
        "No branch can reach the third pin (the way out of the pin is blocked; clear it and the wire appears)",
        "세 번째 핀까지 분기를 연결할 수 없습니다 (핀 앞이 막혀 있습니다. 비우면 와이어가 그려집니다)",
    ),
    (
        "The net has a pin of a component that is not on the sheet",
        "시트에 없는 부품의 핀이 네트에 있습니다",
    ),
    (
        "A connection across blocks (frames) is drawn with name labels, not wires",
        "블록(프레임) 사이의 연결은 와이어가 아니라 이름 라벨로 그립니다",
    ),
    (
        "The way out of a pin is blocked, so no wire can pass (clear the way out of the pin and the wire appears)",
        "핀 앞이 막혀 있어 와이어를 통과시킬 수 없습니다 (핀 앞을 비우면 와이어가 그려집니다)",
    ),
];
