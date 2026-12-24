//! Japanese for `copperweft-io-kicad` and `copperweft-place`.

pub(super) const ENTRIES: crate::locales::Fragment = &[
    (
        "Opening the imported project…",
        "取り込んだプロジェクトを開いています…",
    ),
    (
        "Courtyards converted to bounding boxes",
        "部品のコートヤードを外接矩形に変換",
    ),
    ("KiCad compatibility check", "KiCad 互換性チェック"),
    (
        "Resolve errors before importing.",
        "エラーを解消してから取り込んでください。",
    ),
    (
        "I accept the listed omissions.",
        "上記の情報が失われることを了承します",
    ),
    ("Copy report", "レポートをコピー"),
    ("Import KiCad project", "取り込む"),
    (
        "Import report saved in kicad-import.json",
        "取り込み結果を kicad-import.json に保存しました",
    ),
    (
        "Project rules (estimate) {errors} · Copperweft DRC {total} · Unrouted {open}",
        "プロジェクト規則（推定） {errors} · Copperweft DRC {total} · 未配線 {open}",
    ),
    (
        "Project estimate unavailable",
        "プロジェクトの推定結果を取得できません",
    ),
    (
        "Components {parts} · Nets {nets} · Tracks {tracks} · Vias {vias}",
        "部品 {parts} · ネット {nets} · 配線 {tracks} · ビア {vias}",
    ),
    ("Blocking errors", "取り込めない項目"),
    ("Omitted data", "失われる情報"),
    ("Conversions and defaults", "近似変換・既定値"),
    ("Copperweft DRC", "Copperweft の DRC"),
    (
        "Copperweft DRC errors {errors} · Unrouted {open}. KiCad DRC was not run.",
        "Copperweft の DRC エラー {errors}件 · 未配線 {open}件。KiCad の DRC は実行していません。",
    ),
    ("Custom design rules omitted", "カスタム設計ルールの省略"),
    (
        "Unspecified finish uses HASL",
        "未指定の表面処理に HASL を使用",
    ),
    ("Dielectric plies combined", "絶縁副層を統合"),
    ("Default dielectric permittivity", "比誘電率に既定値を使用"),
    ("Standard stackup used", "標準の積層構成を使用"),
    ("Arcs converted to polylines", "円弧配線を折れ線に変換"),
    (
        "Curved edges converted to polylines",
        "曲線の外形を折れ線に変換",
    ),
    ("Copper text omitted", "銅箔上の文字を省略"),
    ("Drawings or groups omitted", "図形・グループの省略"),
    ("Generated teardrops omitted", "ティアドロップの省略"),
    (
        "Sheet placement rules omitted",
        "シート別の配置ルールを省略",
    ),
    ("Zones split by layer", "ベタを層ごとに分割"),
    ("BOM exclusions omitted", "BOM からの除外指定を省略"),
    (
        "Placement exclusions omitted",
        "実装ファイルからの除外指定を省略",
    ),
    (
        "Custom footprint properties omitted",
        "フットプリントの追加属性を省略",
    ),
    (
        "Schematic omitted in board-only mode",
        "基板のみの取り込みのため回路図を省略",
    ),
    ("Hierarchical sheets omitted", "階層シートの省略"),
    (
        "Hierarchical sheets flattened into one sheet. Child drawings and wiring omitted",
        "階層を 1 枚の回路図にまとめ、子シートの図形と配線経路を省略します。",
    ),
    (
        "Power or schematic-only symbols omitted",
        "電源記号・回路図専用シンボルの省略",
    ),
    (
        "Sheet labels, marks or drawings omitted",
        "ラベル・注記・図形の省略",
    ),
    (
        "Wire paths omitted. Connectivity comes from the PCB",
        "元の結線経路を省略し、基板の接続情報から再描画",
    ),
    (
        "Multiple units grouped by reference",
        "同一部品の複数ユニットを統合",
    ),
    (
        "Copperweft rule defaults used",
        "Copperweft の既定ルールを使用",
    ),
    ("Board rules omitted", "基板の設計ルールを省略"),
    ("Net class fields omitted", "ネットクラス設定の一部を省略"),
    (
        "Project rules omitted in PCB-only mode",
        "PCB 単体の取り込みのためプロジェクト設定を省略",
    ),
    ("Unrouted connections", "未配線の接続"),
    (
        "Select .kicad_sch to link a schematic to its matching PCB. Connections come from the PCB. Sheet placement rules are omitted. Project files import class dimensions, exact assignments and selected minima. Other rules and missing stackup values use defaults. Verify layer thicknesses and finish. Drawings, copper text, teardrops, sourcing and BOM/placement exclusions are omitted. Cached fills use KiCad rules. Check clearances and connectivity before fabrication.",
        "回路図を同名の基板に関連付けるには .kicad_sch を選びます。接続は基板を基準にし、シート別の配置規則は省略します。プロジェクト指定時はネットクラスの寸法、完全一致の割り当て、一部の最小寸法を読み込みます。その他のルールと未指定の積層情報には既定値を使います。各層の厚さと表面処理を確認してください。図形、銅箔文字、ティアドロップ、調達情報、BOM・実装除外設定は省略します。保存済みのベタは KiCad のルールで生成されています。製造前にクリアランスと接続を確認してください。",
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
