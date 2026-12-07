# Clustered Meshの配布サンプル

## Bistro Exterior

- 作者・出典: Amazon Lumberyard, Open Research Content Archive (ORCA), 2017
- 取得元: https://developer.nvidia.com/orca/amazon-lumberyard-bistro
- 元データ: Bistro_v5_2/BistroExterior.fbx（119845216 bytes）
- ライセンス: CC BY 4.0、全文と帰属・改変通知は[BISTRO-LICENSE.txt](BISTRO-LICENSE.txt)
- 改変: Y-up・メートルへの座標変換、ノード配置焼き込み、元材質の定数をcmeshmatへ分離、UV0等の任意属性保存・全画像除外、Spatial Meshlet生成とpartitionClustersによる材質ごとの集約、位置/法線量子化、未圧縮cmesh v6とcmeshmat v1をそれぞれ標準Zstd圧縮
- 変換設定: rendering-sandbox/mesh-converter/config/bistro-exterior.json
- 形状: 2832120 Tri、2903722頂点、686描画クラスタ
- 配布サイズ: cmesh.zst 24773978 bytes（23.63MiB）、cmeshmat.zst 1285 bytes
- SHA-256（cmesh.zst）: `83f681bf5a6c13c7adfb18a2eb0d511ea4be6529b517994e4d3890d7592df12e`

生成モデルは配布用の成果物。元FBXや元テクスチャ、変換の作業用コピーはリポジトリへ含めない。モデル名と出典はUIとcmeshメタデータにも保持する。原作者による改変版への推奨を意味しない。

## San Miguel

- 作者: Guillermo M. Leal Llaguno。2017年版の修正: Morgan McGuire、Guedis Cardenas、Michael Mara、Nicholas Hull
- 出典: Morgan McGuire, [Computer Graphics Archive](https://casual-effects.com/data), July 2017
- 利用条件: 帰属表示付きの研究・教育用途。[原文と改変通知](SAN-MIGUEL-LICENSE.txt)を同梱。CCライセンスではなく、コードやBistroとは利用条件が異なる。
- 改変: OBJの静的形状、UV0等の任意属性と材質定数を保持し、画像除外、Spatial MeshletとpartitionClustersによる材質ごとの集約、位置・法線量子化、cmesh v6 / cmeshmatの標準Zstd圧縮。
- 形状: 5617451 Tri、5896628頂点、1332描画クラスタ
- 配布サイズ: cmesh.zst 50460838 bytes（48.12MiB）、cmeshmat.zst 1184 bytes
