//! Japanese for the autoroute proposal and the schematic editor.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    ("The board is empty", "盤面が空"),
    ("Autoroute", "自動配線"),
    ("Select", "選択"),
    ("Wire", "配線"),
    ("not connected to anything", "どこにも繋がっていない"),
    ("{pin} ({name}) — {net}", "{pin}（{name}）— {net}"),
    (
        "Editing is not possible while the AI is working",
        "AI が作業している間は編集できない",
    ),
    ("Cannot change: {why}", "変えられない: {why}"),
    (
        ". Connected (labels with the same name), but no wire is drawn: {why}",
        "。繋がっている（同じ名前の札）が、線は引いていない: {why}",
    ),
    (
        "That is the same pin. Click a different pin",
        "同じピン。別のピンを押す",
    ),
    ("Connect {from} and {to}", "{from} と {to} を繋ぐ"),
    ("Already connected ({name})", "もう繋がっている（{name}）"),
    (
        "Connected {from} and {to} (new net {name}){note}",
        "{from} と {to} を繋いだ（新しいネット {name}）{note}",
    ),
    (
        "Connected {pin} to {name}{note}",
        "{pin} を {name} に繋いだ{note}",
    ),
    (
        "Cannot merge {keep} and {gone}: both have tracks you routed, or zones, on the board. Remove one of them on the layout page first",
        "{keep} と {gone} はまとめられない: どちらにも盤面に人の引いた線かベタがある。先にアートワークで片方を外す",
    ),
    (
        "Merged {gone} into {keep} (Ctrl+Z if that is wrong){note}",
        "{gone} を {keep} にまとめた（違っていれば Ctrl+Z）{note}",
    ),
    (
        "{pin} is not connected to anything",
        "{pin} はどこにも繋がっていない",
    ),
    ("Disconnect {pin} from {name}", "{pin} を {name} から外す"),
    (
        "Disconnected {pin} from {name}",
        "{pin} を {name} から外した",
    ),
    (
        "Remove {references} from the circuit",
        "{references} を回路から外す",
    ),
    (
        "Removed {references} from the circuit (also gone from the board; Ctrl+Z if that is wrong)",
        "{references} を回路から外した（盤面からも消える。違っていれば Ctrl+Z）",
    ),
    ("The value is unchanged", "変わっていない"),
    (
        "Set the value of {reference} to {value}",
        "{reference} の値を {value} にする",
    ),
    (
        "Changed the value of {reference} to {value}",
        "{reference} の値を {value} にした",
    ),
    (
        "Save under a name first (the library is kept beside the project)",
        "先に名前を付けて保存する（ライブラリはプロジェクトの隣に置く）",
    ),
    ("Library {path}: {why}", "ライブラリ {path}: {why}"),
    (
        "Part {mpn} is not in the library",
        "部品 {mpn} がライブラリに無い",
    ),
    (
        "Add {reference} ({mpn}) to the circuit",
        "{reference}（{mpn}）を回路に足す",
    ),
    (
        "Added {reference} ({mpn}). Connect its pins with the wire tool (W)",
        "{reference}（{mpn}）を足した。配線の道具（W）でピンを繋ぐ",
    ),
    (
        "Undid: moving {reference}",
        "取り消した: {reference} の移動",
    ),
    ("Nothing to undo", "取り消すものが無い"),
    ("Undid: {label}", "取り消した: {label}"),
    (
        "Redid: moving {reference}",
        "やり直した: {reference} の移動",
    ),
    ("Nothing to redo", "やり直すものが無い"),
    ("Redid: {label}", "やり直した: {label}"),
    (
        "Nothing is selected to delete (click a component or a pin)",
        "消すものが選ばれていない（部品かピンを押す）",
    ),
    (
        "Select: click a component to select it, drag to move it. Click a pin to see what it connects to",
        "選択: 部品を押して選ぶ・掴んで動かす。ピンを押すと繋ぎ先が分かる",
    ),
    (
        "Wire: click the two pins to connect, one after the other (Esc to cancel)",
        "配線: 繋ぎたいピンを順に 2 つ押す（Esc でやめる）",
    ),
    (
        "From {pin}. Click the pin to connect it to (Esc to cancel)",
        "{pin} から。繋ぐ先のピンを押す（Esc でやめる）",
    ),
    ("Cancelled. Click on a pin", "やめた。ピンの上で押す"),
    (
        "Click on a pin (a pin is the short line coming out of a component)",
        "ピンの上で押す（ピンは部品から出ている短い線）",
    ),
    ("Pin {pin}", "ピン {pin}"),
    ("Disconnect from net", "ネットから外す"),
    (
        "Disconnect this pin from the net it is connected to (Del)",
        "このピンを、繋がっているネットから外す (Del)",
    ),
    (
        "To connect it, click this pin and the pin to connect it to with the wire tool (W).",
        "繋ぐには、配線の道具（W）でこのピンと繋ぐ先のピンを押す。",
    ),
    (
        "{others} more selected. The one shown is the first.",
        "ほかに {others} 点を選んでいる。出しているのは最初の 1 点。",
    ),
    ("{role} · {count} pins", "{role} ・ {count} ピン"),
    ("Net {name}", "ネット {name}"),
    (
        "Change its role in the \"Nets\" tab.",
        "役割を替えるのは「ネット」タブ。",
    ),
    ("Nothing selected", "何も選んでいない"),
    (
        "Click a component to change its value, or a pin to see what it connects to. Connect with the wire tool (W); add components in the \"Components\" tab. Anything about the schematic as a whole is in the \"Overview\" tab.",
        "部品を押すと値を変えられ、ピンを押すと繋ぎ先が分かる。繋ぐのは配線の道具（W）、部品を足すのは「部品」タブ。回路図全体のことは「全体」タブ。",
    ),
    ("What the circuit contains", "回路の中身"),
    ("Components", "部品"),
    ("Nets", "ネット"),
    ("On the schematic", "回路図の上"),
    ("Arrangement", "並べ方"),
    (
        "Arranged automatically by functional block. Components you have moved stay where they are.",
        "機能の塊ごとに自動で並べる。人が動かした部品は動かさない。",
    ),
    ("Rearrange the schematic", "回路図を並べ直す"),
    (
        "Rearrange automatically. Components you have moved stay where they are",
        "自動で並べ直す。人が動かした部品は動かさない",
    ),
    ("Rearranged the schematic", "回路図を並べ直した"),
    ("Component {reference}", "部品 {reference}"),
    ("Value (e.g. 100nF)", "値（例: 100nF）"),
    ("Change value", "値を変える"),
    ("Remove from circuit", "回路から外す"),
    (
        "Remove this component from the circuit. It is removed from the board too (Del)",
        "この部品を回路から外す。盤面からも消える (Del)",
    ),
    ("Pins and connections", "ピンと繋ぎ先"),
    ("{count} pins", "{count} 本"),
    (
        "Add to the circuit from the library",
        "ライブラリから回路に足す",
    ),
    ("{count} parts", "{count} 点"),
    ("Filter by part number or description", "品番・説明で絞る"),
    ("Reload", "読み直す"),
    (
        "Reload the library (library/ beside the project)",
        "ライブラリ（プロジェクトの隣の library/）を読み直す",
    ),
    (
        "The library has no parts. Add some with \"Import a KiCad part\" below, or ask the AI.",
        "ライブラリに部品が無い。下の「KiCad の部品を取り込む」で足すか、AI に頼む。",
    ),
    ("No part matches.", "当てはまる部品が無い。"),
    ("Add to the schematic", "回路図に足す"),
    (
        "Select a part from the list above",
        "上の一覧から部品を選ぶ",
    ),
    (
        "Placed at the centre of the view. Then drag it into place and connect its pins with the wire tool",
        "画面の中心に置く。置いたら掴んで動かし、配線の道具でピンを繋ぐ",
    ),
];
