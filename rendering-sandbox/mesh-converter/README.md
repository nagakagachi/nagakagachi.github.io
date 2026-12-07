# Mesh Converter

OBJ・静的FBX・glTF/GLBから、材質スロット付きClustered Mesh Format 6とcmeshmat v1へ変換するオフラインツール。wgpu・eguiには依存しない。入力の正本は変更しない。通常はリポジトリ外へ出力し、配布する成果物だけを追加する。

## 実行

```powershell
cargo build --release --manifest-path rendering-sandbox/Cargo.toml --locked -p mesh-converter
.\rendering-sandbox\target\release\mesh-converter.exe convert INPUT.obj OUTPUT.cmesh --license LICENSE.txt --target-meshlets 32 --simplify-ratio 1
.\rendering-sandbox\target\release\mesh-converter.exe inspect OUTPUT.cmesh
```

`--license`省略時は入力と同じフォルダのlicense.txtを読む。ライセンスファイルは必須。出典・ライセンス全文・改変内容をモデルに保持する。許諾や再配布条件を自動判定する機能ではない。

同じ場所に`OUTPUT.cmeshmat`と`OUTPUT.report.json`を生成する。レポートは比較用の中間成果物であり、通常は配布しない。WindowsのビルドにはMSVC C++ビルドツールが必要。依存はCargo.lockで固定する。

## 変換フロー

1. 入力の位置・法線・三角形を取得し、ノード配置を焼き込む。元の材質割り当てと定数、UV0・カラー0・接線を読み、画像は取得しない。
2. 元マテリアルと属性構成ごとにモデル全体の頂点・インデックス空間を統合し、保持する全属性が一致する頂点を共有する。入力オブジェクトや固定セルで分断しない。
3. 指定時だけ、保存する全属性と形状境界を保護する誤差制限付きの削減を行う。既定は削減なし。
4. `build_meshlets_spatial`で小クラスタを生成する。最大256頂点、64〜256 Tri、fill_weight 0.5。比較用に`--meshlet-builder flex`（cone_weight 0、split_factor 2）も選べる。頂点上限・端数などにより64 Tri未満になる場合もある。
5. 同じ元材質の小クラスタへ位置付き`partition_clusters_with_positions`を適用し、目標32 Meshletを1描画クラスタへまとめる。APIの目標単位はTri数ではなく入力Meshlet数。独自の空間分割や併合処理は使わない。
6. グループ内で共有頂点を詰め直し、キャッシュ・頂点参照順を最適化する。実際の頂点数/インデックスを検証してからu16へ変換する。
7. 全クラスタ共通の格子で位置を量子化し、位置u16×3＋Oct8法線の8Bを基本に、存在するUV0・カラー0・接線を追加。未圧縮形式を生成し、出力名が.zstなら全体をZstd圧縮する。検証後に出力する。

`target_meshlets`は1〜192。Meshoptimizerの最大集約数はtarget + target/3、各Meshletは最大256頂点なので、上限設定192でも単純合計65536頂点に収まる。さらに実測の範囲検査と`u16::try_from`を行い、切り詰めによる破損を防ぐ。頂点上限を避ける独自のグループ再分割は行わない。各描画クラスタは単一材質。GPUのクラスタ情報は112Bで、材質スロットと属性レイアウトを持つ。

レポートにはファイル容量、頂点重複率、Tri数とAABB最大辺のmin/p10/p50/p90/p99/max、微小クラスタ数、AABB面積合計、最大頂点数、位置量子化刻み/誤差を出す。クラスタ番号は再変換で変わる。

### 材質分離なしの旧v2での比較（2026-11-29、形状削減なし）

| モデル・方式 | クラスタ数 | 配布MiB | 16 Tri未満 | Tri中央値 |
|---|---:|---:|---:|---:|
| Bistro：旧4mセル＋入力形状内集約 | 11363 | 18.30 | 5081 | 22 |
| Bistro：Spatial＋32 Meshlet集約 | 557 | 15.46 | 0 | 5063 |
| San Miguel：旧方式 | 4371 | 27.45 | 552 | 476 |
| San Miguel：Spatial＋32 Meshlet集約 | 1092 | 27.19 | 0 | 4942 |

両モデルともTri数は維持。位置量子化刻みは比較前後とも0.9765625mm。最大クラスタ頂点数はBistro8365、San Miguel8446。小クラスタが減る一方、描画クラスタの空間範囲は広がる。BistroのAABB最大辺p90は約11.43→23.34m、最大は38.89→57.77m。San Miguelのp90は約4.12→3.51m、最大は34.87mを維持。描画性能の優劣は体系的な計測をしていない。

Spatial/Flexと目標8/16/32を比較した。Flex＋32はBistro13.14MiB、San Miguel24.73MiBだが、位置量子化刻みがそれぞれ3.90625mm / 1.953125mmへ粗くなり、最大辺153.64m / 68.92mのクラスタもできた。容量だけで同品質と扱わず、既定はSpatial＋32を選ぶ。Tri数の厳密な均等化・ワールド範囲の上限は保証しない。

## 含めない情報と表示上の制限

cmeshにはクラスタのmaterial_slotと全スロット数を保存し、実際の名前・アルベド・ラフネス・メタリックは同名の.cmeshmatへ分離する。画像・画像参照は保存せず、UV0・カラー0・接線はcmeshの任意属性として保持する。元の材質IDを尊重し、同名・同じ定数でも統合しない。同じ材質の別オブジェクトはまとめられるが、異なる材質は別クラスタになる。材質全体が小さい場合は小クラスタが残る。

描画は不透明・背面カリングあり。定数は元材質から取得できるものを使い、不足分は仮定数（アルベド0.7、ラフネス0.8、メタリック0）とする。テクスチャだけが持つ色やマスクの輪郭は再現しない。係数が白なら白い表示になる。将来のDDS等への参照は未実装。

## 入力ごとの扱い

- OBJ：座標系を維持し、`units_to_meters`で単位を指定。入力に頂点法線が必要。MTLの定数と割り当てだけを読み、画像は読み込まない。
- FBX：ufbx 0.11.5で右手Y-up・メートル化。geometry_to_worldを焼き込み、法線は逆転置、反転変換では頂点順を反転。Skin/BlendShapeは拒否する。
- glTF/GLB：外部.bin・Data URI・GLBバッファから形状を取得。既定シーン（なければ先頭）を焼き込み、法線なしは面法線を生成。TRIANGLES/STRIP/FANに対応。画像は展開しない。Skin/Morph・未対応の必須拡張は拒否。アニメーションは初期姿勢を使う。

## CLI

`convert`、`inspect`、`config-default OUTPUT.json`、`dialog`、`serve`を用意。従来の`INPUT OUTPUT`形式も使用できる。未知・重複・範囲外の引数は拒否し、JSON設定よりCLIを優先する。既存出力の置換には`--force`が必要。圧縮往復検証後に一時ファイルから成果物を置換する。レポート保存前に失敗しても、保存済みcmeshは検証済み。

| オプション | 意味・初期値 |
|---|---|
| `--meshlet-builder` | `spatial`（既定） / `flex` |
| `--target-meshlets` | 1描画クラスタの集約目標、32（1〜192） |
| `--units-to-meters` | 追加の座標倍率、1 |
| `--simplify-ratio` | Tri削減の目標比、1（削減なし） |
| `--simplify-error` | 削減の許容誤差、0.005m |
| `--license-encoding` | `utf-8` / `windows-1252`。自動判定しない |

## サンドボックスのメニューから変換

```powershell
.\rendering-sandbox\target\release\mesh-converter.exe serve --port 8797
```

1. Scene → Clustered Mesh → cmeshオフライン変換を開く。
2. サービスのポートに合わせ「変換ツールに接続」を押す。
3. 集約Meshlet数・削減比率・ライセンス文字コードを設定し「モデルを変換…」を押す。
4. OSのダイアログで入力・ライセンス・保存先を指定する。
5. 完了後「生成したcmeshを読み込む」を押す。ブラウザのローカル選択では同名の.cmeshと.cmeshmatを2つ同時に選択。ネイティブは.cmesh選択で同名.cmeshmatを読む。

サービスはcmeshmat対応版が必要。旧版は接続時に拒否する。既存の変換サービスを起動したまま新ビルドを検証する場合は別ポートを指定し、UIも合わせる。ネイティブ版は同じフォルダのCLI（開発時はtarget/releaseにも対応）を別プロセスで起動する。

127.0.0.1だけで待ち受け、許可Originはlocalhost/127.0.0.1のHTTPページとhttps://nagakagachi.github.io。POSTにはOriginと専用ヘッダーを要求する。HTTPから任意パスは受け取らず、最後に生成したcmeshと同名cmeshmatだけを取得できる。入力モデルを外部へ送信しない。OSのダイアログはWindows版で対応。

## サンプルと検証

Bistro ExteriorはAmazon Lumberyard / ORCAのCC BY 4.0モデルから生成する。設定はconfig/bistro-exterior.json、出典・改変通知と全文はsite/static/models/clustered-mesh/BISTRO-LICENSE.txt。形状を維持し、元材質でクラスタを分離し、材質定数は別ファイルに保存。UV0・カラー0・接線は存在する場合だけ保持し、全画像を除外する。

San Miguel同梱条件は研究・教育用途、帰属表示付き。改変モデルの公開再配布条件は未確認のため、元データ・生成モデルは同梱しない。形式v1での容量・クラスタ数はv2には適用しない。現行の容量・品質は再変換レポートで確認する。

```powershell
cargo test --manifest-path rendering-sandbox/Cargo.toml --locked -p mesh-converter
```

glTF/GLBの変換・反転配置、欠損または不正な画像を読み込まないこと、上書き拒否、CLI引数・Originを検証する。共通変換はsrc/lib.rs、入力はfbx.rs/gltf_input.rs、クラスタ化はclustering.rs、UI接続はcli.rs/service.rs。インポーターをブラウザWasmへ含めない。

参考：[meshoptimizer](https://github.com/zeux/meshoptimizer)、[ufbx](https://github.com/ufbx/ufbx-rust)、[gltf-rs](https://github.com/gltf-rs/gltf)。

出力は個々のファイルを一時ファイルから置換するが、2ファイルを同時に置換するファイルシステムトランザクションではない。途中でI/Oに失敗した場合は再変換し、両方が生成されたことを確認する。

## 旧cmesh v3（属性パッキング導入前）の実測（2026-11-30）

| モデル | 材質スロット数（既定・未使用を含む） | クラスタ数 | cmeshmat |
|---|---:|---:|---:|
| Bistro | 133 | 649 | 22572 B |
| San Miguel | 282 | 1288 | 45488 B |

両モデルとも三角形数を維持。最大クラスタ頂点数は8964 / 8650で16bit範囲内。Bistroは少量の材質が広範囲に分布するため最大クラスタ辺183.94m、位置量子化刻み3.90625mm・最大誤差約3.38mmとなる。San Miguelは最大辺49.40m、刻み0.9765625mmを維持。材質分離なしのv2との容量比較は量子化精度も異なるため同条件と扱わない。小さい材質グループは小クラスタのまま残る。

## 頂点属性とDebug Surface

cmesh v6はクラスタごとに属性マスク・Format・オフセット・ストライド・UV復元範囲を持ちます。位置と法線のみは8B、UVはUNORM16×2（4B）または広範囲用fp32×2（8B）、カラーはリニアRGBA8（4B）、接線はOct8×2と向きの符号（4B）。追加属性は存在する場合だけ保存します。UVの共通範囲が各軸2を超える場合はfp32を使い、クラスタ境界での復元値の差を防ぎます。UV0・Color0以外は省略を通知し、接線の自動生成は行いません。

Scene → Clustered Mesh → デバッグサーフェイスで、頂点法線・面法線・接線・UV0グリッド・カラー0・属性構成・頂点データ量・クラスタID・材質IDを切り替えます。欠落属性は紫の格子です。選択クラスタには具体的なFormatとB/頂点を、情報欄にはGPUのVB・IB・クラスタ・材質容量を表示します。

Debug Surfaceは専用PSOで、通常Forwardと置き換えます。ZPrePass・IB・カリング結果と位置復元を共有し、表示用LDRへ描くためPreExposure・トーンマップ・フォグを通しません。カラーはリニアからsRGBへ一度だけ変換し、方向やIDは表示用の色として直接出力します。ワイヤは重ねられます。通常PBRでの頂点カラー乗算・ノーマルマップ・UVによるテクスチャ参照はまだ行いません。

旧cmesh v1〜v5は再変換が必要です。変換サービスのprotocolはcmesh-converter-7。旧プロセスを維持した検証環境では新版をポート8797で起動し、UIのポートも合わせます。

## 属性付きcmesh v6の実測（2026-12-01、全体Zstd level 9）

| モデル | 頂点数 | クラスタ数 | cmesh.zst容量 | GPUジオメトリ |
|---|---:|---:|---:|---:|
| Bistro Exterior | 2903722 | 686 | 24773978 B | 63452272 B |
| San Miguel（low-poly） | 5896628 | 1332 | 50460838 B | 128050754 B |

両モデルとも元のTri数を維持。UV範囲が広いため全クラスタでUV0はfp32×2、位置・法線を含め16B/頂点になった。元データからカラー・接線は検出されていない。UVシームの保持により頂点数・容量は旧版より増える。全属性がある場合と欠落が混在する場合は、別の小さな検証用glTFでもテストする。

## 圧縮とランタイムの分離

量子化済みVB・u16 IB・メタデータを単一Zstdフレームへ圧縮します。エンコードは変換側のzstd 0.13.3（C参照実装）、展開はランタイムの純Rust ruzstd 0.9.1です。meshoptimizerの専用VB/IBコーデックは使用せず、クラスタ化・形状簡略化・キャッシュ最適化には引き続きmeshoptimizerを使います。展開後も頂点の量子化は維持されます。旧v1〜v5は再変換してください。

## ファイル形式と配布用圧縮

`.cmesh`（v6）は未圧縮のメタデータ・量子化済みVB・u16 IB、`.cmeshmat`（v1）は未圧縮JSONです。配布用にはそれぞれ全体を標準Zstdで圧縮し、`.cmesh.zst` / `.cmeshmat.zst`とします。圧縮ファイルに独自ヘッダーは付けません。読み込みは末尾の`.zst`でruzstd展開を選択し、その後に共通のモデル・材質ローダーで検証します。GPU転送の配置処理は従来どおりです。

CLIの出力先が`.cmesh`なら両方未圧縮、`.cmesh.zst`なら両方Zstd圧縮です。OS保存ダイアログの既定値は圧縮形式です。ローカル読込では同じベース名のモデルと材質を選択し、各ファイルは圧縮・未圧縮を混在できます。ネイティブはモデルと同じ圧縮形式の材質を優先し、なければ反対の形式を探します。
