//! Japanese for `copperweft-io-kicad` and `copperweft-place`.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    (
        "Select .kicad_sch to link a flat sheet to its matching PCB. Connections come from the PCB. Sheet placement rules are omitted. Project files import class dimensions, exact assignments and selected minima. Other rules and missing stackup values use defaults. Verify layer thicknesses and finish. Drawings, copper text, teardrops, sourcing and BOM/placement exclusions are omitted. Cached fills use KiCad rules. Check clearances and connectivity before fabrication.",
        "単一シートの回路図を同名の基板に関連付けるには .kicad_sch を選びます。接続は基板を基準にし、シート別の配置規則は省略します。プロジェクト指定時はネットクラスの寸法、完全一致の割り当て、一部の最小寸法を読み込みます。その他のルールと未指定の積層情報には既定値を使います。各層の厚さと表面処理を確認してください。図形、銅箔文字、ティアドロップ、調達情報、BOM・実装除外設定は省略します。保存済みのベタは KiCad のルールで生成されています。製造前にクリアランスと接続を確認してください。",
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
