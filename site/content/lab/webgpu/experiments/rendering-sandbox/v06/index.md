---
title: "RenderingSandbox v06 - モデル描画とAmbient Occlusion"
date: "2026-12-08"
lastmod: "2026-12-08"
draft: false
layout: "rust-sandbox"
outputs: ["HTML", "Source"]
view_copy: true
model_upload: true
preview: "preview.png"
preview_alt: "Bistro Exteriorを描画し、建築物の接地や隙間の遮蔽を確認する実行例"
preview_caption: "Bistro Exteriorの実行例。画像・テクスチャを省いたモデルでAOを検証します。"
description: "BistroとSan Miguelのクラスタ描画、cmesh変換、GTAO・Visibility Bitmask・CORTAOの比較と可視化"
---

## モデル描画とAmbient Occlusion

地形とプロシージャル樹木に加え、実際の建築モデルを読み込み、Ambient Occlusion（AO）を比較する実験です。Bistro ExteriorとSan Miguelを、クラスタ化・量子化・圧縮した独自形式のcmeshで同梱しています。Rust / wgpuを使い、通常の頂点シェーダで描画します。Mesh Shaderは使用しません。

主な追加機能は、モデルの読み込みと変換、クラスタ・頂点属性の可視化、3方式のSSAO、CORTAOの中心ピクセル解析、カスケードごとのシャドウ変換です。性能の優劣を示すベンチマークではなく、各方式の挙動を試すためのサンドボックスです。

## 最初に試すには

実行するとBistro Exteriorを自動で読み込み、地形・樹木と合わせて表示します。モデルだけを確認したい場合は、Sceneで地形・樹木・PrimitiveをOFFにしてください。WASDで前後左右、Q/Eで上下移動、ドラッグで視点を回転し、Shiftで加速します。

- **Scene → Clustered Mesh**：配布サンプルの切り替え、ローカルモデルの読み込み、モデル全体を見る。
- **Ambient Occlusion**：GTAO / Visibility Bitmask / CORTAOの切り替え、有効・ライティングへの適用、半径と解像度の調整。
- **Ambient Occlusion → 全画面デバッグ**：Raw AO・Filtered AO・復元法線の表示。
- **Scene → Clustered Mesh → デバッグサーフェイス**：クラスタID、材質ID、頂点属性などの表示。

各設定を右クリックすると、その項目だけを初期値へ戻せます。モデル読み込みでライト・シャドウ・フォグなどの設定は変更しません。「読み込み後にモデル全体を見る」がONの場合だけカメラを合わせます。

## 実モデルの読み込み

### 配布サンプルと容量

| モデル | cmesh.zstの容量 | 利用条件 |
|---|---:|---|
| Bistro Exterior | 約23.6 MiB | CC BY 4.0 |
| San Miguel | 約48.1 MiB | 帰属表示付きの研究・教育用途 |

材質定数は別のcmeshmat.zstに保存し、それぞれ約1〜2 KiBです。初回にはWasmなどの実行用データも取得します。モデルは選択したものを読み込み、初期状態ではBistroを取得します。元FBX・OBJと画像は同梱しません。

[Amazon Lumberyard Bistro / ORCA](https://developer.nvidia.com/orca/amazon-lumberyard-bistro)のモデルを変換し、[帰属・改変通知とCC BY 4.0全文](/models/clustered-mesh/BISTRO-LICENSE.txt)を添えています。San MiguelはGuillermo M. Leal Llagunoによるモデルの2017年改良版を使用し、[出典・帰属・元の利用条件](/models/clustered-mesh/SAN-MIGUEL-LICENSE.txt)を同梱しています。San MiguelにBistroのCCライセンスは適用されません。

### 地形上への配置

「Terrain表面に配置」は既定でONです。モデルの底面中央を地形のXZ原点へ置き、Terrainと共通の高さ関数とFP16値をGPUで評価して、モデル全体を平行移動します。高さオフセットで上下を調整でき、OFFでは元データの座標へ戻ります。地形の平坦化や頂点単位の変形は行わないため、大きな建築物では地形との交差が残る場合があります。

### ローカルモデルとcmeshオフライン変換

「ローカルモデルを開く…」では、変換済みのモデルと材質ファイルを2つ同時に選択します。拡張子は.cmesh / .cmeshmat、またはそれぞれの.zst圧縮版です。配布サンプルは対応する材質を自動取得します。

OBJ・静的FBX・glTF/GLBを変換するCLIも用意しています。Windowsではローカル変換サービスを起動すると、サンドボックスのメニューから入力・ライセンス・保存先を指定できます。ブラウザ内でFBX等を直接変換する機能ではありません。

```powershell
cargo build --release --manifest-path rendering-sandbox/Cargo.toml --locked -p mesh-converter
.\rendering-sandbox\target\release\mesh-converter.exe serve --port 8797
```

Scene → Clustered Mesh → cmeshオフライン変換で接続し、「モデルを変換…」を押します。完了後に「生成したcmeshを読み込む」で確認できます。変換はローカルで行い、モデルを外部へ送信しません。出典・ライセンスの指定は必須ですが、再配布の許諾を自動判定する機能ではありません。CLIの詳細は[コンバータのREADME](source/workspace/mesh-converter/README.md.html)を参照してください。

## cmeshのデータと可視化

元マテリアルごとにmeshoptimizerで小さなMeshletを生成し、位置情報を使ったpartitionClustersで描画用クラスタへ集約します。既定の集約目標は32 Meshletです。各クラスタの実頂点数・参照範囲を検査し、16bitインデックスを使います。固定グリッドセルや入力オブジェクトの境界で細かく分断する方式ではありません。

位置は共通の整数格子へ量子化し、チャンク原点からの16bit差分とOct8法線で基本の8B/頂点に格納します。元データにあればUV0・カラー0・接線も保持し、属性構成・オフセット・形式をクラスタごとに記録します。画像やテクスチャ参照は保存せず、アルベド・ラフネス・メタリックの定数をcmeshmatへ分離します。

未圧縮の.cmeshはメタデータ・量子化済みVB・u16 IBを持ち、配布時はファイル全体を標準Zstdで圧縮した.cmesh.zstにします。材質も同様です。読み込み時は純Rustのruzstdで展開し、GPUへは量子化した頂点を転送します。meshoptimizerは変換時だけ使用し、ランタイムには含めません。

### Meshletに近い構造を、Vertex Shaderで描く

三角形を空間的にまとまりのある小さな集合へ分け、集合ごとに頂点・インデックスと境界情報を持たせる考え方はMeshletと共通です。ただし、この実装の**描画単位はMeshletを集約したプリミティブクラスタ**であり、実行時にMesh Shaderへ渡すものではありません。従来のVertex Shader → ラスタライザ → Pixel Shaderのパイプラインで描画します。

![Bistroの通常描画とクラスタIDの色分け](bistro-clusters.png)

Bistro Exteriorの検証時の実画像です。左は通常描画、右は描画クラスタIDによる色分けで、モデル部分を切り出しています。一つの色が一つのクラスタを表します。クラスタは材質ごとに分離してから空間局所性を考慮して生成されるため、単純な矩形グリッドにはなりません。色はIDのハッシュであり、色の近さが空間的な近さを意味するわけではありません。

#### 小Meshletから、より大きな描画クラスタへ

コンバータは、まずmeshoptimizerのSpatial Meshlet生成で最大256頂点・64〜256 Triを目安とする小クラスタを作ります。頂点上限や端数によって、下限のTri数を満たさないものも生じます。次に位置情報を渡したpartitionClustersで、同じ材質の小Meshletを目標32個ずつ集約します。Meshlet数の目標であり、各描画クラスタのTri数は一定ではありません。

Mesh Shaderの出力上限を満たす必要はないため、描画クラスタは小Meshletより大きくできます。一方、u16 IBに収まる頂点数は守り、集約後にインデックス範囲を検査します。これにより、細かすぎるDrawの増加を抑えながら、モデル全体を一度に描く場合より細かいAABBカリングができます。クラスタを大きくするとDraw数は減りますが、境界が大きくなりカリングは粗くなるため、両者のバランスを取る構成です。

![オフラインのクラスタ生成と、Compute・通常のVertex Shaderによる描画](clustered-vertex-pipeline.svg)

#### GPUで可視性を決め、通常のIndexed Drawへ渡す

実行時の流れは次のとおりです。

1. **Compute ShaderでクラスタAABBを判定**します。メインビューと各CSMは別々の可視結果を持ち、シャドウ側では有効な場合にShadowCasterVolumeCullingも適用します。
2. **クラスタ専用のIndirect引数へ書き込み**ます。indexCount・firstIndex・baseVertexとともに、可視ならinstanceCountを1、不可視なら0にします。各スレッドの書き込み先は別なので、可視数を数えるグローバルAtomicや可視IDリストは不要です。
3. **通常のu16 Index BufferでIndexed Indirect Draw**します。全クラスタのIBを一つのバッファへ連結し、各Drawはその一部分を参照します。クラスタ間でトポロジを共通化したIBではありません。
4. **Vertex ShaderがStorage VBから頂点を復元**します。固定の頂点入力レイアウトでVBを読む代わりに、vertex_indexからクラスタとローカル頂点を特定し、クラスタ固有のオフセット・ストライド・量子化基準で必要なデータを読みます。インデックス付き描画を維持するため、非Indexed描画のように三角形ごとに共有頂点を重複処理する構成を避けられます。

この実装ではbaseVertexを実VBのアドレスではなく、上位16bitにクラスタIDを持つトークンとして使います。ハードウェアがu16のローカルインデックスへ加算したvertex_indexをVSへ渡し、VSは上位16bitをクラスタID、下位16bitをローカル頂点番号として分解します。実際のStorage VBアドレスはクラスタ情報から求めます。クラスタID用の頂点属性とIndirect firstInstanceへの依存を避けた実装です。

ここでGPU駆動なのは**可視判定と描画引数の生成**です。CPUはクラスタ数だけdraw_indexed_indirectを発行し、不可視のDrawはinstanceCount=0でジオメトリを生成しません。GPUが可視クラスタだけのコマンド列を生成する方式ではなく、不可視分のコマンド発行コストまで消えるわけではありません。可視Drawの圧縮・MultiDraw・階層LOD・遮蔽カリングは今後の検討対象です。

### クラスタと頂点属性を見る

「指定クラスタのみ表示」をONにすると、一つのクラスタとAABBを表示します。番号はスライダーや1ずつ増減するボタンで選べ、「選択クラスタを見る」でカメラを寄せられます。

デバッグサーフェイスでは、クラスタID・材質ID・頂点法線・面法線・接線・UV0グリッド・カラー0・属性構成・頂点データ量を確認できます。欠落属性は紫の格子で示し、選択クラスタのFormatとB/頂点、GPUリソース容量も表示します。ワイヤフレームは通常描画へ重ねられ、本体を非表示にすると線も消えます。

## Ambient Occlusionの比較

ZPrePassの深度からView空間の位置と幾何法線を復元し、SSAOを計算します。結果はBasePassの**SkyLight Diffuseだけ**へ適用し、直接光・Specular IBL・フォグを一括で暗くしません。

| 方式 | 遮蔽の表現 | 主な設定 |
|---|---|---|
| GTAO | 複数断面のHorizonから可視率を積分 | 断面数、ステップ数、距離減衰 |
| Visibility Bitmask | 有限厚みの遮蔽物が隠す角度区間をビットで記録 | セクター数、厚み、断面数・ステップ数 |
| CORTAO | 円形遮蔽物で近傍を近似し、半球上の16レイの遮蔽をLUTで評価 | 深度サンプル数、Mipバイアス、傾斜・背面補正 |

ワールド半径、フル/半解像度、深度・法線を考慮した共通空間フィルタ、全画面デバッグ、GPU計測を共通化しています。Raw / Filtered AOは非遮蔽が白、遮蔽が黒です。露出・トーンマッピングを通さず表示します。

![同一視点での3方式のFiltered AO比較](ao-comparison.png)

左からGTAO、Visibility Bitmask、CORTAOのFiltered AOです。既存の検証シーンを同一視点・フル解像度で描いた例で、各方式のサンプリング設定は異なります。同じ処理時間や同じサンプル数による品質比較ではありません。Visibility Bitmaskはcos重みなしの角度近似であり、GTAOと明るさが完全一致するものではありません。

この版には時間蓄積がありません。画面外・裏面の情報が欠ける制約と、深度から復元した幾何法線がシェーディング法線と異なる点にも注意してください。半解像度では深度対応アップサンプルを使いますが、薄い形状の情報を完全には復元できません。GPU計測は方式別の入力準備・評価・フィルタを分けて表示し、環境や設定を揃えて確認できます。今回、方式間の性能優劣は評価していません。

### CORTAOの中心ピクセル解析

[Daniel IshedenのCORTAO](https://github.com/theagentd/CORTAO)をWGSLへ移植しています。16レイ用の公式LUT（18KiB）と、深度に10bit法線を詰めたR32UintのMipデータを使用します。深度バッファを16本のレイで繰り返しマーチする方式ではありません。

CORTAO → デバッグの「中心ピクセルを解析」をONにすると、画面中央付近のAO 1画素が使った情報を表示します。サーフェイスをマゼンタの照準に合わせ、「フリーズ」してからカメラを動かすと横から観察できます。

- 半球上の16レイは緑が非遮蔽、赤が遮蔽です。個別サンプルを選ぶと、そのサンプルの遮蔽レイを黄色で強調します。
- 水色の取得点は採用したサンプル、橙は半径外・半球外などの棄却サンプルです。
- 黄色の輪郭とオレンジの塗りは、受光点から見た円形遮蔽物の角度表現です。取得点へ実物の円盤を配置したものではありません。紫線は法線補正前後の方向です。輪郭は連続的な角度を示し、LUTの量子化を含む実際の遮蔽判定はレイとビット表示で確認します。
- 「取得結果」でRaw AO、遮蔽ビット、採用数、サンプルごとのMip・棄却理由・傾斜補正を確認できます。

表示要素・半球の大きさ・隠れた線の濃さは「表示」で調整できます。フリーズは取得時の座標を保持し、観察カメラを動かしても取り直しません。UIの数値は非同期更新です。通常評価と同じ評価関数を使い、デバッグOFFでは専用バッファを解放します。

CORTAOはAO部分の試験実装です。Bent Normal、参照版専用の空間フィルタ、時間蓄積、サンプル数固定による最適化は含めていません。参照実装の性能を再現するものではありません。移植元の固定コミットとMIT通知は[THIRD_PARTY.md](source/THIRD_PARTY.md.html)に記載しています。

## ディレクショナルシャドウの調整

CSMは4段・1024×1024/段、2048×2048 Atlasです。既定距離は150m、Practical Splitの分割ブレンドλは0.85です。λ=0で等間隔、λ=1で対数分割になります。

「カスケードごとのシャドウ変換」でUniform / LiSPSMを各段に指定できます。既定は最初の段がUniform、それ以外がLiSPSMです。Uniformは正射影、LiSPSMは視線方向への透視ワープで近い領域へ解像度を割り当てる方式です。光と視線がほぼ平行な場合はUniformへフォールバックし、実効方式をUIへ表示します。LiSPSMは視点依存で、Uniformのテクセルスナップと同じ時間的安定性はありません。

バイアスはキャスター側（既定）／レシーバ側／無効を切り替えます。キャスター側はカスケードのワールド空間テクセル寸法とPCF半径に連動する固定補正とSlope-Scaled Biasを使います。既定は0.025テクセル・傾斜係数1.0です。強すぎると影が物体から離れ、弱すぎるとアクネが出るため、Atlas・カスケード格子・影の可視率も併用して確認してください。LiSPSMでは局所密度が変わるため、固定補正のテクセル寸法は代表値による近似です。

## 描画パイプライン

地形・樹木・Primitive・cmeshは共通の描画対象一覧から、ZPrePass → ShadowPass → BasePassへ描画します。AOはZPrePassの後・BasePassの前に計算します。モデルごとの頂点取得は維持し、パス別のPSOバリエーションと表示条件を揃えました。ワイヤフレームと属性表示も同じ可視ジオメトリを使います。BasePassはPreExposure済みHDRリニアへ出力し、トーンマッピングは後段の別パスです。

## 制限と参考資料

モデルはテクスチャなしの不透明描画です。葉・柵のアルファテスト、ガラスの透過、通常PBRでの頂点カラー乗算、スキニングは未対応です。cmesh v6より古い形式は元モデルから再変換が必要です。

- [meshoptimizer：クラスタ生成と最適化](https://github.com/zeux/meshoptimizer)
- [ruzstd：純RustのZstdデコーダー](https://github.com/KillingSpark/zstd-rs)
- [GTAO原論文：Practical Realtime Strategies for Accurate Indirect Occlusion](https://www.activision.com/cdn/research/PracticalRealtimeStrategiesTRfinal.pdf)
- [XeGTAO：GTAO実装の参考](https://github.com/GameTechDev/XeGTAO)
- [Visibility Bitmask原論文](https://arxiv.org/abs/2301.11376)、[著者のAO解説](https://cdrinmatane.github.io/posts/ssaovb-code/)
- [CORTAO：参照実装・解説](https://github.com/theagentd/CORTAO)
- [Light Space Perspective Shadow Maps：原論文改訂版](https://www.cg.tuwien.ac.at/research/publications/2004/Wimmer-2004-LSPM/Wimmer-2004-LSPM-Revised%20version.pdf)

Rust・WGSL・コンバータのソースは、このページの「ソース」から閲覧できます。ビルド・変換・検証コマンドは付属READMEを参照してください。
