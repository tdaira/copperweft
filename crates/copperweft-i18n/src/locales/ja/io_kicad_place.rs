//! Japanese for `copperweft-io-kicad` and `copperweft-place`.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    (
        "Board only. Default rules and stackup. Drawings, copper text, teardrops, zone fills, sourcing and BOM/placement exclusions are omitted. Refill zones and check connectivity before fabrication.",
        "基板のみ取り込み、設計ルールと積層構成は既定値を使います。図形、銅箔上の文字、ティアドロップ、ゾーンの塗りつぶし、調達情報、BOM・実装リストの除外設定は省略します。製造前にゾーンを再充填し、接続を確認してください。",
    ),
    (
        "Import a KiCad board into a new project. Save changes first.",
        "KiCad 基板を新規プロジェクトに取り込みます。先に変更を保存してください。",
    ),
    (
        "Cannot represent the slot drill {width}×{height} of pad {pad}",
        "パッド {pad} の長穴 {width}×{height} を表せない",
    ),
    (
        "The custom shape of pad {pad} is split into {pieces} islands",
        "パッド {pad} の任意形状が {pieces} 個の island に割れている",
    ),
    (
        "Cannot represent the zone connection setting {setting} of pad {pad}",
        "パッド {pad} のベタ接続の指定 {setting} を表せない",
    ),
    (
        "Cannot represent the attribute {attribute} of pad {pad}",
        "パッド {pad} の属性 {attribute} を表せない",
    ),
];
