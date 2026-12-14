# A64 Phone • Copperweft 高密度配線試験

スマートフォンの主基板を想定した CAD 検証用モデルです。U1、U2 は実際のボール座標、LCD とタッチは参照機の信号順を使います。周辺回路を接続端子に集約しているため、**このまま製造・通電しないでください**。Android 起動、通話、表示、タッチの実機動作は未確認です。

## アプリで一括生成

リポジトリのルートで次を実行します。Python 3.10 以上、Rust 2024 対応の rustc とこのソースツリーが必要です。

```sh
cargo build --release -p copperweft-app
./target/release/copperweft-app
```

画面下部の「AI」プルダウンで実行先を選びます。入力欄には依頼文だけを書きます。切り替えても下書きは残ります。実行中は選択が固定されます。

|選択肢|使い方|
|---|---|
|Claude Code|保存済みの設計を編集します。依頼文を入力し「AI に頼む」を押します。外部コマンドを設定している場合は Custom と表示されます。|
|GPT-6.3 Astra|「例文を入力」を押すか、依頼文を入力し「基板を生成」を押します。入力中は ⌘+Enter でも送信できます。|

Astra の例文は「Allwinner A64、タッチパネル付きスマホの小型12層基板を生成」です。Astra が利用できない場合は生成を停止し、依頼文を入力欄に戻します。標準版の依頼例は「A64のタッチ対応スマートフォン基板を標準サイズで生成」です。

A64 を生成する前に未保存の変更を保存してください。既存の基板は変更しません。実行ディレクトリの `generated/A64-<番号>/A64.cwft` を新規作成し、検査と出力の完了後に開きます。出力先の親は `COPPERWEFT_OUTPUT_DIR` で変更できます。

Astra の接続先はプルダウンの右に表示されます。`OPENAI_API_KEY` 設定時に OpenAI Responses API（API利用料が発生し得ます）、未設定時にログイン済みの Codex CLI を使います。モデルは `gpt-6.3-astra` です。ChatGPT ログインでは Codex CLI 0.177.1 以上を使います。macOS では標準のインストール先にある ChatGPT 同梱版を優先し、それ以外は PATH の codex を使います。キーは環境変数で渡し、入力欄には書かないでください。アプリから渡す情報は分類用の指示と今回の依頼文です。元の設計データや会話履歴は添付しません。依頼文は生成したプロジェクトのログに残ります。

Astra の役割は2種類の設計からの選択です。未対応という応答は拒否します。任意の寸法や回路の合成には対応しません。部品配置、配線、ERC、DRC、画像・製造データの出力はローカルの生成プログラムと Copperweft が担当します。通常の AI 依頼には既存の設定が使われます。

## 画面での編集

- レイアウトの「全体」で層数を決めてから「積層構成」を開き、各層の銅厚と直下の絶縁層の厚さを µm で入力します。表面仕上げと合計厚を確認して「積層を適用」を押します。
- 「自動」タブで「引き出し配線」を開き、端子名（例 U1.A1）とビアの絶対座標（単位省略時は mm）を入力します。プレビュー後に提案を採用するか破棄します。生成した `fanout.json` は同一の配置でまだ配線していない基板に一括で読み込めます。採用後には DRC を確認してください。
- 自動配線が進まない場合は探索格子を半ピッチずらし、最大4通りを調べます。

## 試験の範囲

|対象|モデルに含めた内容|
|---|---|
|U1 Allwinner A64|15 × 15 mm、ピッチ 0.65 mm。23 × 23 の格子に396ランド。350端子を配線し、使用しない46端子を開放。表4-1を図7-1と照合し、表の GND 一覧にない A1、A23 は図と PinePhone 回路に従い GND に接続。|
|U2 LPDDR3|12 × 11.5 mm、列間 0.8 mm、行間 0.65 mm の178球。162端子を配線。DQ のバイト入替えは参照機のシート4に準拠。B4 は FORESEE の NC 定義。|
|J1 液晶|Xingbangda XBD599 相当、720 × 1440、ST7703、4レーン MIPI DSI を想定。24極、0.5 mm ピッチと固定用 GND 4点。7番 ID2 は開放。LED 昇圧部は M3 に集約。|
|J2 静電容量タッチ|Goodix GT917S 相当。6極と固定用 GND 2点。1 GND、2 SDA（PH1）、3 SCL（PH0）、4 TP_3V、5 INT（PH4）、6 RESET（PH11）。SDA・SCL に各 2 kΩ。|
|M1〜M5|eMMC、PMIC・充電、バックライト、Wi-Fi・Bluetooth、LTE・GNSS の信号端子。|
|M6〜M9|慣性・地磁気・照度近接センサー、音声、フラッシュ・RGB、クロックの信号端子。|
|J3〜J12|SIM・microSD、USB-C、背面・前面カメラ、スピーカー・マイク、電池、キー・振動、デバッグ、セルラー・Wi-Fi アンテナの接続境界。|

**モデルの限界**　M1〜M9、J3〜J12 の末尾が _IF の部品はテスト用の独自ランド群です。実在するモジュールと互換性はありません。J1・J2 も固定タブ位置を仮定した検証用形状です。液晶とタッチセンサー本体は基板外の FPC 接続を想定しています。R・C は配線試験用の代表値です。BOM と座標は試験データです。

## 再現手順

リポジトリ直下で Rust と Python 3.10 以上を使い、出力先には未作成のパスを指定します。Python の外部依存はありません。

```sh
cargo build --release -p copperweft-app
python3 examples/a64-phone/build.py /tmp/a64-phone
target/release/copperweft-app /tmp/a64-phone/A64.cwft
CW_FAB_CHECK=/tmp/a64-phone/A64.cwft cargo test --release -p copperweft-app a_project_reads_back_as_its_netlist -- --ignored --nocapture
```

最後のテストは製造データを読み戻し、ネットリストとの一致を検査します。

## CAD 実装

- `board stackup stack.json` が現在の層数に対して銅厚・絶縁層厚・表面仕上げを設定します。L1/L12 は 35 µm、内層は 18 µm。絶縁層は中央が 100 µm、他は 70 µm。合計 1.05 mm、ENIG。製造業者の確定仕様は未取得です。
- `board fanout fanout.json` は escapes の pin からパッド座標、層、ネットを引き、任意の bends を通って via に接続します。tracks は net、layer、points を持ちます。距離は単位付き文字列、層番号は1始まりです。全行を処理後に一度だけゾーンを再計算し、保存します。既存の同一座標ビア、重複端子、不正入力は保存前に拒否します。幾何学的な違反は別途 board check で検出します。
- 専用ルーター channels.rs を生成スクリプトから呼びます。標準の board route とは独立した検証用実装です。0.325 mm 格子のビア間を A* で探索し、内層 L3〜L10 から各接続に1層を選びます。対角線の交差と、ビアに近すぎる斜め経路を禁止。多端子ネットには最小全域木を使い、未完了時は失敗した枝を優先します。L2/L11 は GND、L1 は引き出し、L12 はビアのランドです。
- tuning.py は DSI、USB、メモリの12ペアに対し、短い側に空き領域内の迂回を追加します。pairs.json の値は表層引き出しを含み、垂直ビアを除いた中心線長です。等長性は遅延保証とは異なります。データ各ビットとストローブ間のタイミング制約は未適用です。

## 結果の読み方

pins.csv は全982パッドの座標とビア対応、apply.json は ERC と63個の未使用端子、check.json は DRC と未配線、fab は比較用 Gerber とドリルです。全シンボルのピン種別は接続試験用の passive です。ERC ではドライバー競合、電源電圧、起動順序を評価できません。テスト用の設定は線幅・間隔各 0.10 mm、ビア径 0.32 mm、ドリル径 0.15 mm、最小環状幅 0.085 mm です。

実機設計には周辺 IC の回路化、電源プレーンと電流容量の再設計、保護回路、DDR タイミング、差動間隔・基準面・インピーダンス、RF 整合、熱、筐体と FPC の干渉、OS・ドライバの検証が必要です。電源とアンテナにも試験用の一律線幅を適用しています。

## 参照資料

- [Allwinner A64 Datasheet v1.1](https://cdn.hackaday.io/files/9499406405216/A64_Datasheet_V1.1.pdf) p.15–22、62–63
- [FORESEE 178-ball LPDDR3](https://files.pine64.org/doc/datasheet/pine64/FORESEE%20178ball%2012x11.5%20LPDDR3%2016G%20Spec%20V1.0-1228.pdf) p.6、8
- [PinePhone 1.2b 回路図](https://files.pine64.org/doc/PinePhone/PinePhone%20v1.2b%20Released%20Schematic.pdf) シート4、5、7、9、11〜15
- [PINE64 部品一覧](https://pine64.org/documentation/PinePhone/Further_information/Components/)

## 小型版 42 × 50 mm

```sh
python3 examples/a64-phone/build.py /tmp/a64-compact --compact
target/release/copperweft-app /tmp/a64-compact/A64.cwft
CW_FAB_CHECK=/tmp/a64-compact/A64.cwft cargo test --release -p copperweft-app a_project_reads_back_as_its_netlist -- --ignored --nocapture
```

通常版は従来どおりオプションなしで生成できます。小型版は compact.py の専用配置を使い、部品外形の間にモデル上 0.15 mm 以上を確保します。各層の探索と長さ調整の範囲を小型版の外形内に制限します。直線部分だけで十分な長さを確保できないときは、曲がりを含む短い区間の別経路も調べます。ビアの追加や線幅・クリアランスの縮小はありません。

82部品、266ネット、982ランドは共通です。小型版の面積は 2,100 mm²。前述の機能モデルの制約は同じです。機構部品、電池、アンテナ、FPC の曲げと実装高さはモデル化していません。
