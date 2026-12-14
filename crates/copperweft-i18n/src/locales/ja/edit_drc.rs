//! Japanese for `copperweft-edit` and `copperweft-drc`.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    ("Undo: {label}", "取り消し: {label}"),
    ("Lock", "ロック"),
    ("Unlock", "ロックを外す"),
    (
        "The segment to move was not found",
        "動かす辺が見つからない",
    ),
    (
        "A locked track cannot be moved (unlock it first)",
        "ロックされた線は動かせない（ロックを外してから）",
    ),
    (
        "It cannot be moved that far (it would pass a connection on the way, or the segment would flip over)",
        "そこまでは動かせない（途中の繋がりを通り過ぎる・辺が裏返る）",
    ),
    (
        "{item} is inside {keepout}",
        "{item} が {keepout} の中にあります",
    ),
    (
        "{a} and {b} are closer than {clearance}",
        "{a} と {b} の間隔が {clearance} 未満です",
    ),
    (
        "{item}: annular ring {annular} is below the minimum {limit}",
        "{item}: アニュラリング {annular} が下限 {limit} を下回っています",
    ),
    (
        "{item}: drill diameter {drill} is below the minimum {limit}",
        "{item}: ドリル径 {drill} が下限 {limit} を下回っています",
    ),
    (
        "{item}: track width {width} is below the fabrication minimum {limit}",
        "{item}: 線幅 {width} が製造下限 {limit} を下回っています",
    ),
    (
        "{a} and {b} are closer than the fabrication minimum {limit}",
        "{a} と {b} の間隔が製造下限 {limit} 未満です",
    ),
    (
        "The holes of {a} and {b} are {distance} apart, less than the minimum {limit}",
        "{a} と {b} の穴の間隔 {distance} が下限 {limit} 未満です",
    ),
    (
        "{via} is drilled in the land of {pad}: the hole draws the solder away (move it off the land, or have the fab fill and cap it)",
        "{via} が {pad} のランドの中に開いています。穴がはんだを吸い込みます（ランドの外へ移すか、穴埋め・蓋めっきを指定してください）",
    ),
    (
        "{item} is within {clearance} of the board edge",
        "{item} が基板端から {clearance} 以内にあります",
    ),
    (
        "{item} cannot be placed here (rule '{rule}')",
        "{item} はここに置けません（ルール '{rule}'）",
    ),
    (
        "{item} is not connected to the other copper of net '{net}'",
        "{item} がネット '{net}' の他の銅と繋がっていません",
    ),
];
