# v06のジオメトリ描画

- Terrain・Primitive・Foliage・ClusteredMeshは、SceneDrawListとRenderer::draw_modelsを通して描画する。ワイヤや属性表示だけ別のモデル表示条件を作らない。
- パスはGeometryPass、描画先はGeometryViewで明示する。ビュー番号の大小からZPreとShadowを推測しない。
- モデル固有の頂点取得・変形・LOD・GPUカリング・Indirect生成は各バックエンドが所有する。PSO生成・選択と共通バインド規則はgeometry_pipeline.rsのGeometryPipelinesへ集約する。
- ジオメトリのPSOを追加するときは、モデル側へ深度比較・書き込み・出力形式を直書きしない。GeometryPass::stateの契約とShaderEntryを使う。片面／両面の材質特性はZPre・Shadow・Baseで一致させる。
- ZPreとShadowは深度用シェーダを共有する。Baseとの位置復元も共通ジオメトリ関数を使用する。不透明の深度パスにはPSを設けない。将来Maskedに対応するときは、全パスで同一の形状と被覆判定になるよう設計する。
- BaseはPreExposure済みHDRリニアへ出力する。TonemappingはPostProcess。属性値をそのまま確認するDebugSurfaceは表示用出力へ描くが、同じ描画一覧・PSOファミリー・可視データを使う。
- PSOキーに含まれる状態を変更する場合はキャッシュと保持上限を確認する。未生成PSOの初回生成は同期処理なので、非同期化済みと説明しない。
- 描画構造を変更した場合はRustの契約・WGSL・共有レイアウトのテストに加え、DX12の--smoke --geometry-pipeline-only --modelで全モデルのパス切り替え・属性表示・非表示時のワイヤを検証する。ブラウザ用Wasmとローカルプレビューも再ビルドする。


# Ambient Occlusionの拡張

- AOの入力準備・方式評価・共通フィルタ・可視化はambient_occlusion.rsで管理する。方式を増やす際はAoMethodと評価パスへ追加し、rawの可視率（非遮蔽=1）という契約を守る。
- AOはZPreの後、Baseの前へ発行する。現状のWebGPUでは同一Queue上の逐次処理であり、Shadowと非同期並列化したと説明しない。
- Surface Shaderは方式に依存しない可視率をSkyLight Diffuseへ適用する。直接光・Specular IBL・フォグを一括で暗くしない。
- AOの中間結果は画面全体で可視化する。露出・Tonemappingを適用せず、計算OFF時に古い結果を使用しない。
- 数値参照の--ao-reference-onlyとモデル統合の--ao-onlyで、平面の自己遮蔽・遮蔽物・解像度・フィルタ・深度と露出への独立性を検証する。

- サンプリング設定とao-sampling.wgslはAO方式間で共有する。共通Uniformと評価専用Uniformを分離し、Surface Shaderへ方式固有の設定を追加しない。
- 方式ごとの評価PSOは同じBindGroupLayoutとRaw可視率出力を使う。方式切り替えを理由にテクスチャを再生成しない。
- Visibility Bitmaskはcos重みなしの等角セクター近似。GTAOの解析積分と同一の積分と説明しない。ビット幅境界（0、32）・厚みゼロ・厚み増加時の単調性をGPU参照テストで確認する。

- CORTAOは固定コミット420b168d88dd6f9276077ba62f3711cac9d7b46cのWGSL移植。公式16レイLUTとそのMIT通知を保持する。LUTのレイ数を評価コードと一致させ、整数ビット列を補間しない。
- CORTAOのpacked深度/法線Mipは平均化しない。参照の選択パターンで一つのサーフェイス情報を保持する。+Z共通View空間と-Z前方の参照演算の変換を明示する。GTAO/VBの入力・Surface Shaderへ座標規約変更を波及させない。
- CORTAOはAOのみ。共通フィルタを使い、Bent Normal・参照専用フィルタ・時間蓄積・参照版相当の最適化があると説明しない。画面半径上限がワールド半径を制限する点を数値参照シーンでも考慮する。

- CORTAOの中心ピクセル解析はambient_occlusion/inspector.rsとhost/cortao_ui.rsへ分離する。通常版と記録版でcortaoEvaluateを共有し、通常版は空の記録関数でStorageへの書込みを持たない。デバッグOFF/方式変更で専用資源を解放する。
- フリーズは取得バッファと取得時View→Worldを固定し、観察カメラのViewProjectionだけを変更する。画面サイズ変更で固定内容を破棄しない。UI用コピーは非同期・間引き更新とし、描画はGPUの取得バッファを直接参照する。
