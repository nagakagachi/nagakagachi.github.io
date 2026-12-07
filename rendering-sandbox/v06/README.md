# RenderingSandbox v06 - Clustered Mesh

v05から独立したモデル描画とAmbient Occlusionの実験版。クラスタ化・量子化・保存用圧縮した静的モデルを、通常の頂点シェーダで描画する。公開済みのv04/v05の実装は変更しない。

## 構成

- ../clustered-mesh：ランタイム形式、量子化規約、読み込み検証
- ../mesh-converter：オフラインOBJ/FBX/glTF/GLBコンバータ、設定と容量レポート
- src/clustered_mesh.rs：Storage VB・共有IB、GPUカリング、Indirect描画
- src/shaders/clustered-*.wgsl：位置・法線復元、材質定数PBR、AABBカリング

ZPre→CSM→Forward HDR→PostProcessの既存経路に接続する。メインと4つのシャドウビューは独立したカリング引数を持つ。クラスタごとに専用Indirectスロットを更新し、集約Atomicは使わない。不可視DrawもCPUから発行するため、コマンド圧縮・MultiDraw最適化は今後の課題。

共有IBは異なるチャンクのインデックス列を連結したバッファ。baseVertexの上位16bitへチャンクIDを符号化し、VSで実際のStorage VBオフセットへ変換する。firstInstance拡張や頂点属性は不要。チャンク数は符号付きbaseVertexの範囲から32768以下とする。

cmesh v6は位置・法線・IB・クラスタと材質スロットを持ち、定数は.cmeshmatへ分離。UV0・カラー0・接線を任意属性として保持し、画像・テクスチャ参照は持たない。全ジオメトリを不透明として描き、深度パスはPSなし。同じ形状をメイン・シャドウ・Forwardで使う。旧v1/v2/v3/v4/v5は再変換が必要。モデル用nearは0.05m。LinearDepth可視化とフォグの深度復元も合わせる。

## ローカル実行

```powershell
cargo run --manifest-path rendering-sandbox/Cargo.toml --locked -p rendering-sandbox-v06 --bin sandbox-v06 -- --model C:/path/model.cmesh
cargo run --manifest-path rendering-sandbox/Cargo.toml --locked -p rendering-sandbox-v06 --bin sandbox-v06 -- --smoke --model C:/path/model.cmesh --capture C:/path/captures
```

Web版・Windows版とも、Scene → Clustered Meshの「モデルを読み込む…」から.cmeshを読み込む。サーバーへ送信しない。モデル読み込みは既存のレンダリング設定を維持する。「読み込み後にモデル全体を見る」がONの場合だけカメラを合わせる。モデル全体表示とクラスタ色分けをUIから切り替える。「指定クラスタのみ表示」とクラスタ番号スライダーで、描画チャンクを一つずつ確認できる。指定クラスタのみ表示ではAABBの12辺をLDRデバッグ描画で重ねる。全辺を確認するため深度テストは行わず、通常のサーフェイス描画には影響させない。「選択クラスタを見る」でそのAABBへカメラを寄せる。

## ビルド

```powershell
python tools/build_rust.py --version v06 --destination <リポジトリ外の出力先>
python tools/build_site.py --drafts --destination <リポジトリ外のサイト出力先>
```

cmesh v6の読み込みは純Rustのruzstd 0.9.1です。WasmビルドにC/C++コンパイラやWASI SDKは不要です。オフラインコンバータはmeshoptimizerによる最適化とZstdの参照エンコーダーを使うため、引き続きネイティブC/C++環境を必要とします。

## サンプルとローカルモデル

Scene → Clustered Meshに「配布サンプル」と「ローカルモデルを開く…」を併設。カタログは`site/static/models/clustered-mesh/catalog.json`。起動時はBistro Exteriorを自動取得する。他のサンプルは読み込みボタンで取得し、ローカルファイルと同じデコーダーへ渡す。ネイティブ版の--model指定は起動時サンプルより優先する。ファイル上限は512MiB。読み込み中・失敗・キャンセルはeguiへ表示する。

Bistro Exteriorを共有アセットとして同梱し、v06以降のページ間で重複を避ける。既存ファイルを別品質のモデルで上書きせず、変換条件を変えた配布モデルには別ファイル名を付ける。詳細は`site/static/models/clustered-mesh/README.md`。

San Miguelはローカルだけで選べる候補。プレビュー時に`tools/build_site.py --drafts --model-samples DIRECTORY`を指定すると、カタログのlocal_onlyエントリに一致するモデルと材質だけを一時ステージへ追加する。公開ビルドではこの引数を拒否する。`san-miguel.cmesh.zst` / `san-miguel.cmeshmat.zst`を用意すること。元ファイル・生成物はGitへ追加しない。

FBX/glTF/GLBの変換はオフラインコンバータの共通処理で行う。Scene → Clustered Mesh → cmeshオフライン変換から、ローカルサービスを介して入力と保存先を選択できる。


## cmeshオフライン変換とワイヤフレーム

OBJ・FBX・glTF/GLBをオフラインでcmeshへ変換できます。Windowsでは、先に`mesh-converter serve --port 8797`を起動し、Scene → Clustered Mesh → cmeshオフライン変換の「変換ツールに接続」から利用します。「モデルを変換…」を押し、OSのダイアログで入力・出典/ライセンス・保存先を選び、完了後に「生成したcmeshを読み込む」を押します。ブラウザのローカル選択では同名の.cmeshと.cmeshmatを2つ同時に指定します。配布サンプルは両方を自動取得します。モデルは外部へ送信しません。

CLIは`convert`、`inspect`、`config-default`、`dialog`、`serve`を用意しています。実行ファイルのビルドは`cargo build --release --manifest-path rendering-sandbox/Cargo.toml --locked -p mesh-converter`。生成先は`rendering-sandbox/target/release/mesh-converter.exe`です。引数・変換条件・対応範囲はソース一覧のmesh-converter/README.mdを参照してください。元材質の割り当てと定数を保持し、画像は読み込まず、UV0・カラー0・接線は存在する場合だけ読み込みます。

描画のワイヤフレーム表示はcmeshにも適用します。三角形IBからGPUで線用の16bit IBを生成し、メインビューのカリング結果と指定クラスタの抽出結果を共有します。線用IBは最初にONにした時だけ生成し、表示中のフレームはIndirect引数だけを更新します。OFF時には解放します。深度テストで隠れた線を抑え、サーフェイスの深度は変更しません。元の三角形トポロジを表示します。


## モデル描画と描画パス

地形・樹木・Primitive・Cmeshは、フレームごとに一度作成する`SceneDrawList`から描画します。モデルの表示条件はここで決定し、全パスが同じリストを参照します。

```text
表示設定 / Modeler → SceneDrawList
  ├─ ZPrePass          → GeometryPass::ZPre     / Main
  ├─ ShadowPass        → GeometryPass::Shadow   / Shadow { cascade }
  ├─ BasePass          → GeometryPass::Base     / Main
  └─ WireframePass     → GeometryPass::Wireframe/ Main
```

`Renderer::draw_models`がモデル種別ごとの`draw(view, pass, ...)`を呼びます。各モデルはジオメトリ固有の頂点取得シェーダと材質の片面／両面設定を`GeometryPipelines`へ渡します。PSOファミリーは`geometry_pipeline.rs`の共通パス定義から生成し、`GeometryPass`でZPre / Shadow / Base / Wireframe / DebugSurface / DebugWireframeを選びます。地形の描画リソースは`terrain_draw.rs`、樹木は`foliage.rs`、Primitiveは`primitive.rs`、Cmeshは`clustered_mesh.rs`へ分けています。地形の高さ生成、樹木配置・LOD、クラスタカリングなど、固有の生成処理は各バックエンドに残しています。

WireframePassはBasePass後のHDRへ線を重ね、サーフェイス深度を書き換えません。通常描画と同じ可視インスタンス・LOD・クラスタ選択を使います。モデル本体をOFFにすると、カリング結果をフリーズしていても線を描きません。樹木の幹・枝葉とFoliage Modelerのプレビューも対象です。

線用IB/Indirect引数の生成は`wireframe.rs`で共通化しています。各モデルの三角形IBから線IBを初回だけ生成し、フレーム更新では元の可視Draw引数を変換します。樹木のLOD別IBは連結し、通常・線の両方が同じfirstIndexを参照します。線用リソースは表示中だけ保持します。

GPUの回帰検証では、4種類すべてでワイヤONにより表示が変わることと、可視状態をフリーズしたまま本体をOFFにした画像がワイヤOFF時と完全一致することを確認します。

```powershell
cargo run --manifest-path rendering-sandbox/Cargo.toml --locked -p rendering-sandbox-v06 --bin sandbox-v06 -- --smoke --draw-pass-only --model PATH/TO/TEST.cmesh
```

## 頂点属性とDebug Surface

cmesh v6はクラスタごとに属性マスク・Format・オフセット・ストライド・UV復元範囲を持ちます。位置と法線のみは8B、UVはUNORM16×2（4B）または広範囲用fp32×2（8B）、カラーはリニアRGBA8（4B）、接線はOct8×2と向きの符号（4B）。追加属性は存在する場合だけ保存します。UVの共通範囲が各軸2を超える場合はfp32を使い、クラスタ境界での復元値の差を防ぎます。UV0・Color0以外は省略を通知し、接線の自動生成は行いません。

Scene → Clustered Mesh → デバッグサーフェイスで、頂点法線・面法線・接線・UV0グリッド・カラー0・属性構成・頂点データ量・クラスタID・材質IDを切り替えます。欠落属性は紫の格子です。選択クラスタには具体的なFormatとB/頂点を、情報欄にはGPUのVB・IB・クラスタ・材質容量を表示します。

Debug Surfaceは共通PSOファミリーの表示用バリエーションです。通常BasePassの後で、同じSceneDrawListとdraw_modelsを通して可視サーフェイスの表示色を上書きします。ZPrePass・IB・カリング結果と位置復元を共有し、表示用LDRへ描くためPreExposure・トーンマップ・フォグを通しません。カラーはリニアからsRGBへ一度だけ変換し、方向やIDは表示用の色として直接出力します。ワイヤは重ねられます。通常PBRでの頂点カラー乗算・ノーマルマップ・UVによるテクスチャ参照はまだ行いません。

旧cmesh v1〜v5は再変換が必要です。変換サービスのprotocolはcmesh-converter-7。旧プロセスを維持した検証環境では新版をポート8797で起動し、UIのポートも合わせます。

## ファイル形式と配布用圧縮

`.cmesh`（v6）は未圧縮のメタデータ・量子化済みVB・u16 IB、`.cmeshmat`（v1）は未圧縮JSONです。配布用にはそれぞれ全体を標準Zstdで圧縮し、`.cmesh.zst` / `.cmeshmat.zst`とします。圧縮ファイルに独自ヘッダーは付けません。読み込みは末尾の`.zst`でruzstd展開を選択し、その後に共通のモデル・材質ローダーで検証します。GPU転送の配置処理は従来どおりです。

CLIの出力先が`.cmesh`なら両方未圧縮、`.cmesh.zst`なら両方Zstd圧縮です。OS保存ダイアログの既定値は圧縮形式です。ローカル読込では同じベース名のモデルと材質を選択し、各ファイルは圧縮・未圧縮を混在できます。ネイティブはモデルと同じ圧縮形式の材質を優先し、なければ反対の形式を探します。

## 設定と状態遷移

起動時の設定はhost/session.rsのSession::defaultを正本とし、「描画 → 設定・カメラを起動時に戻す」も同じ初期値へ戻します。読み込んだGPU資源は保持します。カメラだけの初期化と「モデル全体を見る」は別操作です。RendererとFoliage Modelerは視点と枝葉LODの選択を別々に保持し、切り替えによってシャドウ等の共有設定を変更しません。カメラ・太陽の固定はアニメーション実行を一時停止し、元のアニメーション指定やカリングのフリーズの指定を上書きしません。

CSMのPractical Splitは「ディレクショナルシャドウ → 分割ブレンド λ」で調整できます。λ=0は等間隔、λ=1は対数分割、既定値は0.85です。設定はモデル読み込みやビュー切り替えで維持し、明示的な初期化で既定値へ戻ります。


## ジオメトリ描画の拡張規則

Rendererは描画対象の一覧とパスの順序を管理し、GeometryViewはMain / Shadow（カスケード番号）を明示します。viewの配列添字はGPUのビュー別資源へアクセスするためだけに使い、パス種別の推測には使いません。ZPre・Base・線・属性表示はMain、Shadowはライトビューという組み合わせを実行時に検証します。

| パス | 出力 | 深度比較 | 深度書き込み |
| --- | --- | --- | --- |
| ZPre / Shadow | 深度のみ（PSなし） | Greater | ON |
| Base | HDRリニア Rgba16Float | Equal | OFF |
| Wireframe | HDR Rgba16Float | GreaterEqual | OFF |
| DebugSurface | 表示用 Rgba8Unorm | Equal | OFF |
| DebugWireframe | 表示用 Rgba8Unorm | GreaterEqual | OFF |

共通ファクトリがPSOとバインド規則を管理します。group 0はビュー別ジオメトリ、BaseとWireframeだけgroup 1にLighting、group 2にPSCを設定します。頂点取得・変形・LOD・カリング・Indirectの生成方法はモデルごとの責務です。木の幹は片面、枝葉は両面として同じファミリーを生成します。PSOを追加するときはモデル内で深度比較や出力形式を直書きせず、GeometryPassの契約と対応するShaderEntryを追加してください。深度とBaseの位置復元は同じジオメトリ関数を使用します。

Shadowは深度用シェーダを共有し、ラスタライザの勾配バイアスだけを変えたPSOを保持します。ジオメトリ・シェーダ・レイアウト・片面／両面が不変なファミリー内で、勾配値のビット表現をキーに最大8種類を保持します。既存値へ戻す操作はPSOを再利用します。未生成値の初回コンパイルは同期処理であり、非同期生成や永続ドライバキャッシュは未対応です。

GPU検証では各モデルのZPre / Shadow / Base、バイアス切り替えによるメイン深度の不変性、cmesh全9属性表示とワイヤの重ね描き、通常表示への復帰、非表示モデルの線が残らないことを確認します。

```powershell
cargo run --manifest-path rendering-sandbox/Cargo.toml --locked -p rendering-sandbox-v06 --bin sandbox-v06 -- --smoke --geometry-pipeline-only --model PATH/TO/TEST.cmesh.zst
```


## Ambient Occlusion

AOはambient_occlusion.rsが所有し、ZPrePass → AO Prepare → AO方式の評価 → AO Filter → ShadowPass → BasePassの順に発行します。WebGPUの単一Queue上で順序通り処理し、非同期Computeとの並列実行は行いません。入力・可視率・フィルタ・表示・ライティング接続は方式から独立させています。方式を追加するときはAoMethodと方式専用設定・評価パスを追加し、rawへ0〜1の可視率（非遮蔽=1）を書きます。共通フローやSurface Shaderへ方式固有の分岐を追加しません。

初版はGTAOです。深度からInfinity-far Reversed ZのLinearDepthをfp32で復元し、不連続を避ける片側差分でView空間の幾何法線を求めます。シェーディング法線やノーマルマップは未入力です。断面への法線投影と両側Horizonの解析積分は原論文とXeGTAOを参照しています。画面端で角度密度が偏らないよう視線周りの正規直交基底で断面を等間隔に取り、その接線を透視投影の微分で画素方向へ写します。テクセル丸めで接平面の下へ外れた点は法線半球の外として除外します。通常のacosとfp32を使い、IGNの固定回転・ステップジッター、半径末尾の距離減衰を行います。空や画面外は遮蔽物にしません。時間蓄積・深度Mip・厚み補正・Bent Normalは未実装です。

UIはSkyの次のAmbient Occlusionにまとめています。「有効（AO計算）」と「SkyLight Diffuseに適用」は独立し、フル解像度／縦横1/2、半径、方式を共通設定とします。断面数・片側ステップ数・固定ジッターはサンプリングへまとめ、距離減衰や厚みは選択方式の子項目、フィルタとデバッグも別の子項目です。全パラメータは共通の右クリック初期化に対応します。

デバッグはRaw AO / Filtered AO / 復元法線を画面全体へ表示し、露出・Tonemapping・フォグを通しません。メインRawDepth / LinearDepth表示が優先されます。計算OFFでは可視率1として表示し、古い結果を適用しません。通常シェーディングではSkyLight Diffuseだけに乗算し、直接光・Specular IBL・フォグは変更しません。

GPU資源はAO解像度のLinearDepth R32Float、法線Rgba16Float、Raw/Filtered R32Floatの計20B/ピクセルに、CORTAO用のpacked Mip（最大約5.33B/ピクセル）とLUT 18KiBを加えたものです。初期値はフル解像度・半径1.5m・4断面×両側×4ステップ（最大32深度参照/AOピクセル）・5×5の深度/法線対応空間フィルタです。入力準備とフィルタの参照数は別です。半解像度では代表ピクセルから評価し、Surface Shaderの4近傍深度対応アップサンプルで境界の混入を抑えます。小さいジオメトリの欠落は起こり得ます。

GPU計測にはAO Prepare / AO GTAO / AO Filterを個別表示します。フィルタOFFも共通出力へコピーする短いComputeパスを実行します。通常フレームではCPUへのAO読み戻しや同期waitはありません。

```powershell
sandbox-v06 --smoke --ao-reference-only
sandbox-v06 --smoke --ao-only --model PATH/TO/bistro-exterior.cmesh.zst --capture OUTPUT_DIR
```

参照：Jimenezら [GTAO](https://www.activision.com/cdn/research/PracticalRealtimeStrategiesTRfinal.pdf)、[XeGTAO](https://github.com/GameTechDev/XeGTAO)。参照コードの通知はTHIRD_PARTY.mdへ記載しています。


## Visibility Bitmask AOと方式共通化

Ambient Occlusionの方式選択にVisibility Bitmaskを追加しました。共通サンプリング設定（断面数・片側ステップ数・IGN）と方式固有設定を分離し、GTAOは距離減衰、Visibility Bitmaskは視線方向の厚み（既定0.2m）とセクター数（8 / 16 / 32、既定32）を持ちます。方式を切り替えても設定を保持します。既定方式はGTAOのままです。

Visibility Bitmaskは、サンプルの前面と視線方向へ厚みを与えた背面を断面の角度区間へ写し、法線の半球内を等角セクターへ分割してuintのビットへ記録します。同じセクターはORで統合し、空いているセクターの割合をpopcountから求めます。厚み0は遮蔽なしです。半径は探索範囲の上限ですが、GTAOの距離減衰は使用しません。薄い遮蔽物の背後に角度の隙間を残せる一方、厚みの仮定・セクター量子化による誤差があります。原著者のAO解説に沿ったcos重みなしの占有率近似で、GTAOのcos重み付き解析積分と同一ではありません。間接反射光は未対応です。

ao-sampling.wgslへ位置復元・視線周りの断面・透視投影・サンプル取得を共通化しました。方式は共通の評価BindGroupLayoutとRaw R32Float出力を使用し、切り替え時のテクスチャ再生成は不要です。共通Uniformは80B、評価専用Uniformは48Bに分け、Surface Shaderやフィルタから方式固有パラメータを分離しています。ビットマスクは断面ごとの一時uintであり、ピクセルごとのマスクテクスチャは追加していません。既存の20B/AOピクセルのテクスチャ、空間フィルタ、半解像度アップサンプル、全画面デバッグ、Diffuse適用を共有します。GPU計測は選択方式に応じAO GTAO / AO Visibility Bitmaskとなります。

参照：[Therrienらの論文](https://arxiv.org/abs/2301.11376)、[著者によるAO実装解説](https://cdrinmatane.github.io/posts/ssaovb-code/)。

## 地形上のモデル配置

「Terrain表面に配置」は既定ON。GPUの1 invocationで地形と共通の高さ関数を評価し、1m格子・FP16の原点標高にモデルの底面中央を合わせる。地形生成条件または配置条件の変更時だけ更新し、全描画パス・クラスタカリング・AABB表示が16Bの配置バッファを参照する。CPUへの16B非同期コピーはカメラのモデル全体表示とCPU側の補助AABB用であり、GPUカリング結果は読み戻さない。カメラ移動によるHeight Clipmapの更新ではモデルを動かさない。地形・樹木も既定ON。頂点単位の追従や地形の平坦化は行わない。

`--smoke --placement-only`でGPUのHeight Clipmap実値との一致、地形条件変更、OFF時の元座標復帰を検証する。

## CORTAO

Ambient Occlusionの方式にCORTAOを追加。共通の半径・解像度・計測・SkyLight Diffuse適用・Raw/Filtered AO表示を利用する。サンプリングは専用の深度サンプル数（既定16、1〜64）と固定ハッシュ。16レイの公式LUT（18KiB）で円形遮蔽物の遮蔽をまとめ、上位Mipでは深度と10bit Spheremap法線を同じR32Uintから取得する。packedデータは最大8段、約5.33B/AO画素を共通の20B/AO画素へ追加する。方式切替で作り直さず、CORTAO選択中だけPackと評価を実行する。

参照： https://github.com/theagentd/CORTAO/tree/420b168d88dd6f9276077ba62f3711cac9d7b46c 。LUTの出典とMIT通知はTHIRD_PARTY.md。移植対象はAOのみ。Bent Normal、参照専用空間フィルタ、時間蓄積、コンパイル時サンプル数による展開最適化は未対応。固定シード・共通フィルタで方式を比較し、最適化済み参照版の性能値をこのデモの性能とは扱わない。GTAOを既定のままとする。

### CORTAO中心ピクセル解析

メニューはAmbient Occlusion → CORTAO → デバッグ。「中心ピクセルを解析」をONにすると、AO解像度の中心1画素を専用の1 invocationで取得する。通常評価と同じcortaoEvaluateを呼び、通常版は空の記録関数、解析版だけがStorage Bufferへ出力する。評価式やSurface Shaderへデバッグ分岐を複製しない。解析OFFまたは別方式では専用PSO・バッファを保持しない。

取得点・法線・採用/棄却理由、受光半球、16レイの遮蔽、円形遮蔽物の角度領域、補正前後の方向を表示する。個別サンプルを選ぶと、その遮蔽物が隠すレイを黄色で強調する。青い領域は受光点を中心とした角度表現であり、取得位置に実在する円盤ではない。表示倍率は説明用の半球だけを変え、AO評価には影響しない。メインDepthを参照して隠れた線を薄く描く。

「フリーズ」はGPU取得内容と取得時View→Worldを保持する。カメラを動かしても受光点と遮蔽情報は動かず、表示のViewProjectionだけを更新する。解像度変更ではメインDepthのバインドだけを更新し、固定した取得内容を破棄しない。Raw/Filtered等の共通表示は「全画面デバッグ」に分離する。

記録はヘッダー160B＋最大64×80B＝5,280B。GPU描画はこのバッファを直接読む。UI用コピーは同容量を非同期で取得し、ライブ時は12フレーム間隔、固定時は最新を一度だけ取得する。数値は遅れて表示される場合があるが、描画やカリングの判断には戻さない。対話描画の同期waitはない。計測ラベルAO CORTAO Inspectで取得処理を確認できる。GPU参照は通常AO不変・記録ビット一致・フリーズと復帰・OFF解放を検証する。
