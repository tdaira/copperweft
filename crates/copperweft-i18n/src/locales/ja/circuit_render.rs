//! Japanese for `copperweft-circuit` and `copperweft-render`.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    (
        "Net {net} has only {count} pin(s)",
        "ネット {net} にピンが {count} 本しかない",
    ),
    (
        "{pin} is a pad that symbol {symbol} does not have",
        "{pin} はシンボル {symbol} に無いパッド",
    ),
    (
        "Net {net} has {count} driving pins",
        "ネット {net} に駆動する端子が {count} 本ある",
    ),
    (
        "Net {net} has {count} pins that supply power",
        "ネット {net} に電源を出す端子が {count} 本ある",
    ),
    (
        "A pin that must not be connected is on net {net}",
        "繋いではいけない端子がネット {net} に乗っている",
    ),
    (
        "Net {net} has only power-receiving pins and no source",
        "ネット {net} は電源を受ける端子だけで、供給元が無い",
    ),
    (
        "Net {net} has only inputs and no pin that drives it",
        "ネット {net} は入力だけで、駆動する端子が無い",
    ),
    (
        "Power and GND are drawn as a symbol on each pin, not as wires",
        "電源・GND は、線ではなく端子ごとの記号で描く",
    ),
    (
        "A net with 4 or more pins is drawn with name labels, not wires",
        "ピンが 4 本以上のネットは、線ではなく名前の札で描く",
    ),
    (
        "No branch can reach the third pin (the way out of the pin is blocked; clear it and the wire appears)",
        "3 本目のピンへ枝を通せない（端子の先がふさがっている。空けると線になる）",
    ),
    (
        "The net has a pin of a component that is not on the sheet",
        "シートに無い部品のピンがある",
    ),
    (
        "A connection across blocks (frames) is drawn with name labels, not wires",
        "ブロック（枠）をまたぐ繋ぎは、線ではなく名前の札で描く",
    ),
    (
        "The way out of a pin is blocked, so no wire can pass (clear the way out of the pin and the wire appears)",
        "端子の先がふさがっていて線を通せない（端子の先を空けると線になる）",
    ),
];
