//! Japanese for the application's core files.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    ("{path} does not exist", "{path} が無い"),
    ("Opened the demo board", "デモ基板を開いた"),
    ("Opened {path}", "{path} を開いた"),
    (
        "{status} ({count} footprints differ from the library)",
        "{status}（ライブラリと違うフットプリント {count} 件）",
    ),
    ("Could not open {path}", "{path} を開けない"),
    (
        "{path} is not a Copperweft project. Starting with an empty board",
        "{path} は Copperweft のプロジェクトではない。空の基板で始める",
    ),
    ("Creating a new project at {path}", "{path} に新しく作る"),
    ("New board", "新しい基板"),
    (
        "Nothing to route ({failed} could not be routed)",
        "引くものが無い（引けなかった {failed} 本）",
    ),
    ("Proposal: {count} changes", "提案: {count} 件の変更"),
    ("Cannot route: {why}", "配線できない: {why}"),
    (
        "the routing grid's pitch is zero or negative",
        "配線グリッドの間隔が 0 以下",
    ),
    (
        "there is no area or no layer to route on",
        "配線する範囲か層が無い",
    ),
    (
        "the routing grid is too large ({nodes} cells); use a coarser pitch",
        "配線グリッドが大きすぎる（{nodes} マス）。間隔を粗くする",
    ),
    ("Accepted {count} changes", "{count} 件を採用した"),
    (
        "Accepted {count} changes (refilled {filled} zones)",
        "{count} 件を採用した（ベタ {filled} 枚を塗り直した）",
    ),
    ("Cannot accept: {why}", "採用できない: {why}"),
    ("No symbol", "シンボルが無い"),
    (
        "Enter where the symbols are (the place that holds `.kicad_sym`)",
        "シンボルの置き場を入れる（`.kicad_sym` がある所）",
    ),
    ("No `.kicad_sym` in {path}", "{path} に `.kicad_sym` が無い"),
    (
        "{path} had no symbol matching this board's part numbers",
        "{path} に、この基板の品番に合うシンボルが無かった",
    ),
    (
        "Imported {count} symbols",
        "シンボル {count} 個を取り込んだ",
    ),
    (
        "Cannot run ERC without symbols. Import them first",
        "シンボルが無いので ERC を回せない。先に取り込む",
    ),
    (
        "ERC: {errors} errors / {warnings} warnings ({checked} nets decided, {skipped} undecided)",
        "ERC: 誤り {errors} / 注意 {warnings}（判断した {checked} 本、降りた {skipped} 本）",
    ),
    ("DRC could not run to the end", "DRC を最後まで回せなかった"),
    ("Enter a name to save under", "保存先の名前を入れる"),
    (
        "Cannot save: someone else is writing and the turn to write has not come. Wait a little, read again, and retry",
        "保存できない: ほかの者が書いている最中で、書く番が回ってこない。少し待って、読み直してからもう一度",
    ),
    (
        "Cannot save: someone else rewrote the project between reading and writing (revision {from} → {to}, {by}). Read the current state again (status, board placement and so on) and retry",
        "保存できない: 読んでから書くまでの間に、ほかの者が書き換えた（版 {from} → {to}、{by}）。いまの様子を読み直して（status・board placement など）、もう一度打つ",
    ),
    ("Saved to {path}", "{path} に保存した"),
    ("Cannot save: {why}", "保存できない: {why}"),
    ("Save as", "名前を付けて保存"),
    (
        "A project is created as a folder. A relative name is a path from where the program was started.",
        "プロジェクトはフォルダとして作られる。相対の名前は、起動した場所からの道になる。",
    ),
    ("Save", "保存"),
    ("Cancel", "やめる"),
    ("Cancelled saving", "保存をやめた"),
    (
        "Choose where to save the project (a .cwft folder is created)",
        "プロジェクトの保存先を選ぶ（.cwft フォルダが作られる）",
    ),
    (
        "Cannot copy the project to {path}: {why}",
        "プロジェクトを {path} にコピーできない: {why}",
    ),
    (
        "Choose a project (a .cwft folder) — unsaved changes will be discarded",
        "プロジェクト（.cwft のフォルダ）を選ぶ — 保存していない変更は捨てられる",
    ),
    (
        "Choose a project (a .cwft folder)",
        "プロジェクト（.cwft のフォルダ）を選ぶ",
    ),
    ("Cancelled opening", "開くのをやめた"),
    (
        "{name} is not a Copperweft project",
        "{name} は Copperweft のプロジェクトではない",
    ),
    ("Start a new board", "新しい基板を始める"),
    (
        "There are unsaved changes. Discard them and start a new board?",
        "保存していない変更がある。捨てて新しい基板を始める？",
    ),
    ("Discard and start", "捨てて始める"),
    (
        "Components on the schematic cannot be deleted here. Remove them on the schematic page: {references}",
        "回路図にある部品は回路図ページで外す: {references}",
    ),
    (
        "There are unsaved changes. Save them before closing?",
        "保存していない変更がある。閉じる前に保存する？",
    ),
    ("Save and close", "保存して閉じる"),
    ("Discard and close", "捨てて閉じる"),
    ("This cannot be undone.", "この操作は取り消せない。"),
    ("Discard and revert", "捨てて戻す"),
    ("{reference} is marked DNP", "{reference} を未実装にした"),
    (
        "{reference} is no longer marked DNP",
        "{reference} の未実装を外した",
    ),
    (
        "The Del key does not delete components. Use the delete button",
        "Del キーでは部品は消えない。消すボタンを使う",
    ),
    ("Open a project", "プロジェクトを開く"),
    (
        "Enter the path to the project folder (.cwft). A relative path starts from where the program was started.",
        "プロジェクトのフォルダ（.cwft）への道を入れる。相対の道は、起動した場所から。",
    ),
    (
        "Unsaved changes will be discarded",
        "保存していない変更は捨てられる",
    ),
    ("Open", "開く"),
    ("The name to save under is empty", "保存先の名前が空"),
    (
        "{path} already exists and is not a Copperweft project. Use another name",
        "{path} は既にあり、Copperweft のプロジェクトではない。別の名前にする",
    ),
    ("Clearance", "クリアランス"),
    ("Keepout", "キープアウト"),
    ("Board edge", "基板端"),
    ("Fab minimum track width", "製造限界の線幅"),
    ("Fab minimum clearance", "製造限界のクリアランス"),
    ("{label} violations: {count}", "{label}違反 {count} 件"),
    ("No board outline", "基板の外形が無い"),
    (
        "{violations}. Fix them before exporting",
        "{violations}。直してから出す",
    ),
    (", ", "・"),
    ("Wrote {count} files to {dir}", "{dir} へ {count} 個出した"),
    ("Cannot export: {why}", "出せない: {why}"),
    (
        "Choose the folder for the fabrication files (it is created if it does not exist)",
        "発注ファイルを入れるフォルダを選ぶ（無ければ作られる）",
    ),
    ("Cancelled exporting", "発注ファイルの出力をやめた"),
    (
        "{path} is a file, not a folder",
        "{path} はフォルダではなくファイル",
    ),
    (
        "Enter the board outline's width and height in mm",
        "外形の幅と高さを mm で入れる",
    ),
    (
        "The board outline's width and height must be greater than 0",
        "外形の幅と高さは 0 より大きく",
    ),
    (
        "Set the board outline to {width} × {height} mm",
        "外形を {width} × {height} mm にした",
    ),
    ("L{layer}  Tracks {tracks}", "L{layer}  配線 {tracks}"),
    (" / Zones {nets}", " / ベタ {nets}"),
    ("No net is selected", "ネットが選ばれていない"),
    ("Set {net} to \"{role}\"", "{net} を「{role}」にした"),
    ("No component is selected", "部品が選ばれていない"),
    ("Nothing changed", "変わっていない"),
    (
        "Set value \"{value}\" and part number \"{mpn}\"",
        "値「{value}」品番「{mpn}」を付けた",
    ),
    (
        "Select 2 nets to make a pair that may be joined",
        "繋いでよい組にするネットを 2 つ選ぶ",
    ),
    (
        "A net cannot be tied to itself",
        "同じネットどうしは結べない",
    ),
    (
        "{a} and {b} are already a pair that may be joined",
        "{a} と {b} は既に繋いでよい組",
    ),
    (
        "Made {a} and {b} a pair that may be joined",
        "{a} と {b} を繋いでよい組にした",
    ),
    (
        "Placed {reference}. Drag to move it",
        "{reference} を置いた。ドラッグで動かせる",
    ),
    (
        "Deleted {count} objects (Ctrl+Z brings them back)",
        "{count} 個を消した（Ctrl+Z で戻せる）",
    ),
    ("Refilled {filled} zones", "ベタ {filled} 枚を塗り直した"),
    ("Cancelled", "やめた"),
    ("Box-selected: {count} objects", "囲んで選んだ: {count} 個"),
    ("Schematic", "回路図"),
    ("Layout", "アートワーク"),
    ("Unrouted {count}", "未配線 {count}"),
    (
        "Press X to switch. The selected component stays selected on the other page",
        "X で行き来する。選んだ部品は移った先でも選ばれている",
    ),
    ("Page: {page}", "画面: {page}"),
    (
        "There is no schematic yet. Give an instruction in \"AI\" below, or add parts from the \"Components\" tab",
        "回路図はまだ無い。下の「AI」から指示するか、「部品」タブから部品を加える",
    ),
    (
        "Moved {reference} (automatic rearrangement will not move it)",
        "{reference} を動かした（自動の並べ直しでは動かさない）",
    ),
    (
        "Editing is locked while the AI is working",
        "AI が作業している間は編集できない",
    ),
    ("Net {net} ({pins} pins)", "ネット {net}（{pins} ピン）"),
    (
        "Wire: press the pin to connect · S returns to select",
        "配線: 繋ぎたいピンを押す ・ S で選択へ戻る",
    ),
    (
        "Press the pin to connect to · Esc / right click cancels",
        "繋ぐ先のピンを押す ・ Esc / 右クリックでやめる",
    ),
    (
        "Click to select · Drag to move a component · R rotates · Del removes · W wires · Right drag pans the view",
        "クリックで選ぶ ・ ドラッグで部品を動かす ・ R で回す ・ Del で外す ・ W で配線 ・ 右ドラッグで画面を動かす",
    ),
    (
        "AI is working — editing is locked (looking and zooming still work)",
        "AI が作業中 — 編集はロックしている（見る・拡大はできる）",
    ),
    (
        "The project was rewritten elsewhere ({by}). Saving will overwrite it with what is here",
        "ほかの所でプロジェクトが書き換えられた（{by}）。保存すると、こちらの内容で上書きする",
    ),
    ("Loaded: {by}", "読み込んだ: {by}"),
    (
        "Editing is locked while the AI is working. The last action was undone",
        "AI が作業している間は編集できない。いまの操作は取り消した",
    ),
    ("Chip 0402", "チップ 0402"),
    ("Chip 0603", "チップ 0603"),
    ("Chip 0805", "チップ 0805"),
    ("Chip 1206", "チップ 1206"),
    ("Pin header 1x4", "ピンヘッダ 1x4"),
    ("Language", "言語"),
    ("Language: {name}", "言語: {name}"),
    // The 3D preview (`view3d.rs`)
    ("3D", "3D"),
    (
        "The board as it will be made: solder mask, silkscreen and component bodies. Nothing can be edited here",
        "作られる基板の姿: レジスト、シルク、部品の外形。ここでは編集できない",
    ),
    (
        "Draw the board outline on the layout page to see the board in 3D",
        "アートワークで基板外形を描くと、基板を 3D で見られる",
    ),
    ("Top", "表"),
    (
        "Look at the top of the board, straight on",
        "基板の表を真上から見る",
    ),
    ("Bottom", "裏"),
    (
        "Look at the bottom of the board, turned over top to bottom",
        "基板の裏を見る（上下に裏返す）",
    ),
    ("Whole board", "全体"),
    (
        "Bring the whole board back into view (F, or double-click)",
        "基板全体が入るように戻す（F、またはダブルクリック）",
    ),
    (
        "Parts are drawn from the 3D models their footprints refer to",
        "部品はフットプリントが参照する3Dモデルで描画",
    ),
    (
        "{count} parts have no 3D model to show: their bodies are sized from the pads",
        "{count} 個の部品は表示できる3Dモデルがなく、外形はパッドから決めた大きさ",
    ),
    ("Unplaced {count}", "未配置 {count}"),
    (
        "Components not placed yet: still piled at the origin, or outside the board outline",
        "まだ配置していない部品の数（原点に重なったまま、または基板外形の外にある）",
    ),
    (
        "Component bodies are approximate: sized from the pads, not from the parts",
        "部品の外形は目安: 実物ではなくパッドから決めた大きさ",
    ),
    (
        "Drag to turn the board · right-drag to move it · scroll to zoom",
        "ドラッグで基板を回す · 右ドラッグで動かす · スクロールで拡大縮小",
    ),
];
