use super::reset::ResetResponse;
// 操作パネルは共通設定を編集するだけで、GPUコマンドを発行しない。
impl super::State {
    pub(super) fn inspector(&mut self, ui: &mut egui::Ui) {
        let defaults = super::session::Session::default();
        let camera_defaults = self.session.default_camera();
        ui.small("各パラメータを右クリックで初期値に戻します");
        let mut modeler = self.session.modeler;
        ui.horizontal(|ui| {
            ui.selectable_value(&mut modeler, false, "Renderer");
            ui.selectable_value(&mut modeler, true, "Foliage Modeler");
        });
        if self.session.switch_view(modeler) {
            self.invalidate_view_state();
        }
        if self.session.modeler {
            ui.horizontal(|ui| {
                for (name, yaw, pitch) in
                    [("正面", 0., 0.), ("斜め", 0.65, 0.5), ("上面", 0., 1.50)]
                {
                    if ui.button(name).clicked() {
                        self.session.camera.yaw = yaw;
                        self.session.camera.pitch = pitch;
                        let target = glam::Vec3::new(
                            0.,
                            if self.session.preview.mode == 0 {
                                self.session.model.height * 0.5
                            } else {
                                0.8
                            },
                            0.,
                        );
                        let radius =
                            if self.session.preview.count > 1 && self.session.preview.mode == 0 {
                                (self.session.preview.count as f32).sqrt().ceil() * 18.
                            } else {
                                18.
                            };
                        self.session.camera.position =
                            target - self.session.camera.forward() * radius;
                    }
                }
            });
            ui.checkbox(
                &mut self.session.settings.modeler_silhouette,
                "シルエット表示",
            )
            .reset_value(
                &mut self.session.settings.modeler_silhouette,
                defaults.settings.modeler_silhouette,
            );
            ui.collapsing("樹木モデリング", |ui| {
                egui::ComboBox::from_label("プレビュー")
                    .selected_text(
                        ["樹木", "枝葉部品", "枝葉LOD比較"][self.session.preview.mode as usize],
                    )
                    .show_ui(ui, |ui| {
                        for (i, n) in ["樹木", "枝葉部品", "枝葉LOD比較"].iter().enumerate()
                        {
                            ui.selectable_value(&mut self.session.preview.mode, i as u32, *n);
                        }
                    })
                    .response
                    .reset_value(&mut self.session.preview.mode, defaults.preview.mode);
                ui.checkbox(&mut self.session.preview.skeleton, "骨格中心線")
                    .reset_value(
                        &mut self.session.preview.skeleton,
                        defaults.preview.skeleton,
                    );
                if self.session.preview.mode == 2 {
                    ui.label("左からLOD0 / LOD1 / LOD2 / LOD3");
                }

                let old = self.session.model.form;
                egui::ComboBox::from_label("樹形")
                    .selected_text(
                        ["円錐", "卵", "球", "傘", "杯", "しだれ"][self.session.model.form],
                    )
                    .show_ui(ui, |ui| {
                        for (i, n) in ["円錐", "卵", "球", "傘", "杯", "しだれ"]
                            .iter()
                            .enumerate()
                        {
                            ui.selectable_value(&mut self.session.model.form, i, *n);
                        }
                    })
                    .response
                    .reset_value(&mut self.session.model.form, defaults.model.form);
                if old != self.session.model.form {
                    self.session.model.shape = crate::models::preset(self.session.model.form);
                }
                ui.add(egui::DragValue::new(&mut self.session.model.seed).prefix("シード "))
                    .reset_value(&mut self.session.model.seed, defaults.model.seed);
                ui.add(egui::Slider::new(&mut self.session.model.height, 3.0..=20.0).text("樹高"))
                    .reset_value(&mut self.session.model.height, defaults.model.height);
                ui.add(egui::Slider::new(&mut self.session.model.crown, 2.0..=10.0).text("樹冠幅"))
                    .reset_value(&mut self.session.model.crown, defaults.model.crown);
                ui.add(
                    egui::Slider::new(&mut self.session.model.bend, 0.0..=3.0).text("主幹の曲がり"),
                )
                .reset_value(&mut self.session.model.bend, defaults.model.bend);
                ui.add(egui::Slider::new(&mut self.session.model.branches, 0..=3).text("主要枝数"))
                    .reset_value(&mut self.session.model.branches, defaults.model.branches);
                ui.add(
                    egui::Slider::new(&mut self.session.model.sockets, 4..=48).text("取り付け数"),
                )
                .reset_value(&mut self.session.model.sockets, defaults.model.sockets);
                ui.add(
                    egui::Slider::new(&mut self.session.preview.count, 1..=100).text("配置本数"),
                )
                .reset_value(&mut self.session.preview.count, defaults.preview.count);
                ui.add(egui::Slider::new(&mut self.session.preview.wood_lod, 0..=2).text("幹LOD"))
                    .reset_value(
                        &mut self.session.preview.wood_lod,
                        defaults.preview.wood_lod,
                    );
                egui::ComboBox::from_label("枝葉規模クラス")
                    .selected_text(["小", "中", "大"][self.session.model.class])
                    .show_ui(ui, |ui| {
                        for (i, n) in ["小", "中", "大"].iter().enumerate() {
                            ui.selectable_value(&mut self.session.model.class, i, *n);
                        }
                    })
                    .response
                    .reset_value(&mut self.session.model.class, defaults.model.class);
                egui::ComboBox::from_label("バリエーション")
                    .selected_text(
                        ["扇状", "丸い塊", "垂れ枝", "松風"][self.session.model.variation],
                    )
                    .show_ui(ui, |ui| {
                        for (i, n) in ["扇状", "丸い塊", "垂れ枝", "松風"].iter().enumerate()
                        {
                            ui.selectable_value(&mut self.session.model.variation, i, *n);
                        }
                    })
                    .response
                    .reset_value(&mut self.session.model.variation, defaults.model.variation);
                ui.add(
                    egui::Slider::new(&mut self.session.model.spread, 0.4..=1.8).text("枝の広がり"),
                )
                .reset_value(&mut self.session.model.spread, defaults.model.spread);
                ui.add(
                    egui::Slider::new(&mut self.session.model.opening, 0.4..=1.6).text("葉の開き"),
                )
                .reset_value(&mut self.session.model.opening, defaults.model.opening);
                ui.add(egui::Slider::new(&mut self.session.model.depth, 0.4..=1.8).text("奥行き"))
                    .reset_value(&mut self.session.model.depth, defaults.model.depth);
                ui.add(
                    egui::Slider::new(&mut self.session.model.leaf_size, 0.4..=1.6)
                        .text("葉のサイズ"),
                )
                .reset_value(&mut self.session.model.leaf_size, defaults.model.leaf_size);
                ui.add(
                    egui::Slider::new(&mut self.session.model.radius, 0.01..=0.08).text("幹の太さ"),
                )
                .reset_value(&mut self.session.model.radius, defaults.model.radius);
                ui.add(
                    egui::Slider::new(&mut self.session.model.taper, 0.5..=2.0)
                        .text("幹のテーパー"),
                )
                .reset_value(&mut self.session.model.taper, defaults.model.taper);
                ui.collapsing("樹形パラメータ", |ui| {
                    for i in 0..20 {
                        let (a, b) = crate::models::SHAPE_RANGES[i];
                        ui.add(
                            egui::Slider::new(&mut self.session.model.shape[i], a..=b)
                                .text(crate::models::SHAPE_NAMES[i]),
                        )
                        .reset_value(
                            &mut self.session.model.shape[i],
                            crate::models::preset(self.session.model.form)[i],
                        );
                    }
                    self.session.model.shape[2] =
                        self.session.model.shape[2].max(self.session.model.shape[1]);
                    self.session.model.shape[15] =
                        self.session.model.shape[15].max(self.session.model.shape[14]);
                });
            });
        }
        ui.heading("RenderingSandbox v06");
        ui.label("Rust / wgpu / egui");
        ui.separator();
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.session.measure, "GPU計測")
                .reset_value(&mut self.session.measure, defaults.measure);
            ui.checkbox(&mut self.session.continuous, "連続描画")
                .reset_value(&mut self.session.continuous, defaults.continuous);
        });
        if !self.profiler.supported() {
            ui.label("GPU Frame：計測非対応");
        } else if let Some(ms) = self.profiler.milliseconds {
            ui.label(format!("GPU Frame：{ms:.3} ms"));
            ui.small(format!(
                "計測フレーム #{}・平滑値／停止中は最終値",
                self.profiler.frame
            ));
        } else {
            ui.label("GPU Frame：取得中");
        }
        ui.collapsing("GPU計測・比較", |ui| {
            ui.label(format!(
                "直近240サンプル・ウォームアップ残り {}・計測省略 {}",
                self.profiler.warmup_remaining(),
                self.profiler.skipped
            ));
            if ui.button("統計をリセット").clicked() {
                self.profiler.reset();
            }
            egui::ScrollArea::horizontal()
                .id_salt("gpu-time-scroll")
                .show(ui, |ui| {
                    egui::Grid::new("gpu-time-table")
                        .striped(true)
                        .show(ui, |ui| {
                            for title in ["区間", "最新 ms", "中央値", "P95", "件数"] {
                                ui.label(title);
                            }
                            ui.end_row();
                            for (name, window) in &self.profiler.history {
                                if let Some((n, last, median, p95)) = window.summary() {
                                    ui.label(*name);
                                    ui.label(format!("{last:.3}"));
                                    ui.label(format!("{median:.3}"));
                                    ui.label(format!("{p95:.3}"));
                                    ui.label(n.to_string());
                                    ui.end_row();
                                }
                            }
                        });
                });
            ui.small("パスの和とFrame時間は一致しません。設定・解像度変更で統計をリセットします");
            if ui
                .checkbox(
                    &mut self.session.camera_locked,
                    "比較用にカメラ・太陽を固定",
                )
                .reset_value(&mut self.session.camera_locked, defaults.camera_locked)
                .changed()
                && self.session.camera_locked
            {
                self.profiler.reset();
            }
            ui.small("A/Bは設定と視点を保存します。読み込んだモデルは切り替えません");
            for i in 0..2 {
                ui.horizontal(|ui| {
                    let name = if i == 0 { "A" } else { "B" };
                    if ui.button(format!("{name}を保存")).clicked() {
                        self.comparisons[i] = Some(super::Snapshot {
                            session: self.session.clone(),
                        });
                    }
                    if ui
                        .add_enabled(
                            self.comparisons[i].is_some(),
                            egui::Button::new(format!("{name}を復帰")),
                        )
                        .clicked()
                    {
                        let value = self.comparisons[i].as_ref().unwrap();
                        self.restore_session(value.session.clone());
                    }
                });
            }
        });
        ui.collapsing("描画", |ui| {
            if ui.button("設定・カメラを起動時に戻す").clicked() {
                self.reset_session();
            }
            egui::ComboBox::from_label("描画解像度")
                .selected_text(self.session.resolution.label())
                .show_ui(ui, |ui| {
                    for mode in super::resolution::Resolution::ALL {
                        ui.selectable_value(&mut self.session.resolution, mode, mode.label());
                    }
                })
                .response
                .reset_value(&mut self.session.resolution, defaults.resolution);
            ui.label(format!(
                "現在 {}×{}",
                self.renderer.size[0], self.renderer.size[1]
            ));
            ui.checkbox(&mut self.session.settings.culling, "フラスタムカリング")
                .reset_value(
                    &mut self.session.settings.culling,
                    defaults.settings.culling,
                );
            ui.checkbox(&mut self.session.settings.freeze, "カリング・配置をフリーズ")
                .reset_value(&mut self.session.settings.freeze, defaults.settings.freeze);
            ui.checkbox(&mut self.session.settings.wire, "ワイヤーフレーム")
                .reset_value(&mut self.session.settings.wire, defaults.settings.wire);
        });
        ui.collapsing("カメラ", |ui| {
            if ui.button("カメラを初期位置に戻す").clicked() {
                self.session.reset_camera();
                self.renderer.reset_frozen_views();
            }
            ui.add(
                egui::Slider::new(&mut self.session.settings.ev, -10.0..=15.0).text("露出 EV100"),
            )
            .reset_value(&mut self.session.settings.ev, defaults.settings.ev);
            ui.add(egui::Slider::new(&mut self.session.settings.fov, 30.0..=110.0).text("画角"))
                .reset_value(&mut self.session.settings.fov, defaults.settings.fov);
            ui.add(
                egui::Slider::new(&mut self.session.camera.speed, 1.0..=1000.0)
                    .logarithmic(true)
                    .text("移動速度"),
            )
            .reset_value(&mut self.session.camera.speed, camera_defaults.speed);
            ui.label(format!(
                "XYZ {:.1} / {:.1} / {:.1}",
                self.session.camera.position.x,
                self.session.camera.position.y,
                self.session.camera.position.z
            ));
            let forward = self.session.camera.forward();
            ui.label(format!(
                "向き XYZ {:.3} / {:.3} / {:.3}",
                forward.x, forward.y, forward.z
            ));
        });
        ui.collapsing("ライト", |ui| {
            ui.checkbox(&mut self.session.settings.direct, "直接光")
                .reset_value(&mut self.session.settings.direct, defaults.settings.direct);
            ui.add(
                egui::Slider::new(&mut self.session.settings.azimuth, 0.0..=360.0).text("方位角"),
            )
            .reset_value(
                &mut self.session.settings.azimuth,
                defaults.settings.azimuth,
            );
            ui.add(
                egui::Slider::new(&mut self.session.settings.elevation, 1.0..=89.0).text("仰角"),
            )
            .reset_value(
                &mut self.session.settings.elevation,
                defaults.settings.elevation,
            );
        });
        egui::CollapsingHeader::new("シャドウ")
            .default_open(true)
            .show(ui, |ui| {
                ui.collapsing("ディレクショナルシャドウ", |ui| {
                    use crate::scene::{CSM_CASCADE_COUNT, CSM_MAX_PCF_RADIUS};
                    ui.label(format!(
                        "{CSM_CASCADE_COUNT} カスケード · 各1024×1024 · Atlas 2048×2048"
                    ));
                    ui.label(format!(
                        "分割: Practical Split（対数 {:.0}% + 等間隔 {:.0}%）",
                        self.session.settings.csm_split_lambda * 100.0,
                        (1.0 - self.session.settings.csm_split_lambda) * 100.0,
                    ));
                    ui.add(
                        egui::Slider::new(&mut self.session.settings.csm_split_lambda, 0.0..=1.0)
                            .step_by(0.01)
                            .text("分割ブレンド λ"),
                    )
                    .reset_value(
                        &mut self.session.settings.csm_split_lambda,
                        defaults.settings.csm_split_lambda,
                    )
                    .on_hover_text("λ=0: 等間隔分割 / λ=1: 対数分割");
                    ui.checkbox(&mut self.session.settings.shadows, "有効（CSM生成）")
                        .reset_value(
                            &mut self.session.settings.shadows,
                            defaults.settings.shadows,
                        );
                    ui.checkbox(
                        &mut self.session.settings.csm_apply_shadow,
                        "シェーディングに適用",
                    )
                    .reset_value(
                        &mut self.session.settings.csm_apply_shadow,
                        defaults.settings.csm_apply_shadow,
                    );
                    ui.add(
                        egui::Slider::new(
                            &mut self.session.settings.shadow_distance,
                            16.0..=16000.0,
                        )
                        .logarithmic(true)
                        .text("CSM距離"),
                    )
                    .reset_value(
                        &mut self.session.settings.shadow_distance,
                        defaults.settings.shadow_distance,
                    );
                    ui.collapsing("カスケードごとのシャドウ変換", |ui| {
                        use crate::shadow_projection::ShadowProjection;
                        for i in 0..CSM_CASCADE_COUNT {
                            ui.horizontal(|ui| {
                                ui.label(format!("カスケード {}", i + 1));
                                egui::ComboBox::from_id_salt(("csm-projection", i))
                                    .selected_text(self.session.settings.csm_projection[i].label())
                                    .show_ui(ui, |ui| {
                                        for mode in
                                            [ShadowProjection::Uniform, ShadowProjection::LiSpsm]
                                        {
                                            ui.selectable_value(
                                                &mut self.session.settings.csm_projection[i],
                                                mode,
                                                mode.label(),
                                            );
                                        }
                                    })
                                    .response
                                    .reset_value(
                                        &mut self.session.settings.csm_projection[i],
                                        defaults.settings.csm_projection[i],
                                    );
                                if self.session.settings.csm_projection[i]
                                    == ShadowProjection::LiSpsm
                                    && self.renderer.shadow_projection_status[i]
                                        == ShadowProjection::Uniform
                                {
                                    ui.small("実効: Uniform");
                                }
                            });
                        }
                        let fallback = self
                            .session
                            .settings
                            .csm_projection
                            .iter()
                            .zip(self.renderer.shadow_projection_status)
                            .any(|(requested, effective)| {
                                *requested == ShadowProjection::LiSpsm
                                    && effective == ShadowProjection::Uniform
                            });
                        if fallback {
                            ui.small("LiSPSM指定段の一部はUniformへフォールバック中");
                        }
                    });
                    use crate::scene::CsmBiasMode;
                    egui::ComboBox::from_label("バイアス適用側")
                        .selected_text(match self.session.settings.csm_bias_mode {
                            CsmBiasMode::None => "無効",
                            CsmBiasMode::Caster => "キャスター側",
                            CsmBiasMode::Receiver => "レシーバ側（従来）",
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut self.session.settings.csm_bias_mode,
                                CsmBiasMode::None,
                                "無効",
                            );
                            ui.selectable_value(
                                &mut self.session.settings.csm_bias_mode,
                                CsmBiasMode::Caster,
                                "キャスター側",
                            );
                            ui.selectable_value(
                                &mut self.session.settings.csm_bias_mode,
                                CsmBiasMode::Receiver,
                                "レシーバ側（従来）",
                            );
                        })
                        .response
                        .reset_value(
                            &mut self.session.settings.csm_bias_mode,
                            defaults.settings.csm_bias_mode,
                        );
                    ui.group(|ui| {
                        ui.strong("キャスター側：シャドウマップ描画時");
                        ui.add_enabled_ui(
                            self.session.settings.csm_bias_mode == CsmBiasMode::Caster,
                            |ui| {
                                ui.add(
                                    egui::Slider::new(
                                        &mut self.session.settings.caster_texel_bias,
                                        0.0..=8.0,
                                    )
                                    .step_by(0.005)
                                    .max_decimals(3)
                                    .text("深度バイアス（テクセル）"),
                                )
                                .reset_value(
                                    &mut self.session.settings.caster_texel_bias,
                                    defaults.settings.caster_texel_bias,
                                );
                                ui.add(
                                    egui::Slider::new(
                                        &mut self.session.settings.caster_slope_bias,
                                        0.0..=8.0,
                                    )
                                    .step_by(0.05)
                                    .max_decimals(2)
                                    .text("Slope-Scaled Bias"),
                                )
                                .reset_value(
                                    &mut self.session.settings.caster_slope_bias,
                                    defaults.settings.caster_slope_bias,
                                );
                            },
                        );
                        ui.small("各カスケードのテクセル寸法とPCF半径に自動連動");
                    });
                    ui.collapsing("レシーバ側：シャドウ参照時（従来）", |ui| {
                        ui.add_enabled_ui(
                            self.session.settings.csm_bias_mode == CsmBiasMode::Receiver,
                            |ui| {
                                ui.add(
                                    egui::Slider::new(
                                        &mut self.session.settings.depth_bias,
                                        0.0..=1.0,
                                    )
                                    .text("深度バイアス m"),
                                )
                                .reset_value(
                                    &mut self.session.settings.depth_bias,
                                    defaults.settings.depth_bias,
                                );
                                ui.add(
                                    egui::Slider::new(
                                        &mut self.session.settings.normal_bias,
                                        0.0..=2.0,
                                    )
                                    .text("法線バイアス m"),
                                )
                                .reset_value(
                                    &mut self.session.settings.normal_bias,
                                    defaults.settings.normal_bias,
                                );
                            },
                        );
                    });
                    ui.add(
                        egui::Slider::new(&mut self.session.settings.pcf, 0..=CSM_MAX_PCF_RADIUS)
                            .text("PCF半径")
                            .custom_formatter(|value, _| {
                                let radius = value.round() as u32;
                                let width = radius * 2 + 1;
                                format!("{radius} ({width}×{width})")
                            }),
                    )
                    .reset_value(&mut self.session.settings.pcf, defaults.settings.pcf);
                    ui.checkbox(
                        &mut self.session.settings.caster_volume,
                        "ShadowCasterVolumeCulling",
                    )
                    .reset_value(
                        &mut self.session.settings.caster_volume,
                        defaults.settings.caster_volume,
                    );
                });
                ui.collapsing("PolarShadowCache", |ui| {
                    use crate::polar_shadow::Mapping;
                    let projection = crate::polar_shadow::Projection::new(
                        self.session.camera.forward(),
                        crate::scene::light(&self.session.settings),
                        self.session.settings.fov,
                        self.renderer.size[0] as f32 / self.renderer.size[1] as f32,
                    );
                    let csm_distance = self.session.settings.shadow_distance;
                    let o = &mut self.session.settings.polar;
                    let od = defaults.settings.polar;
                    ui.checkbox(&mut o.enabled, "有効")
                        .reset_value(&mut o.enabled, od.enabled);
                    ui.checkbox(&mut o.apply_shadow, "シェーディングに適用")
                        .reset_value(&mut o.apply_shadow, od.apply_shadow);
                    egui::ComboBox::from_label("マッピング")
                        .selected_text(o.mapping.label())
                        .show_ui(ui, |ui| {
                            for mode in [Mapping::FullDisk, Mapping::ViewFitted] {
                                ui.selectable_value(&mut o.mapping, mode, mode.label());
                            }
                        })
                        .response
                        .reset_value(&mut o.mapping, od.mapping);
                    ui.checkbox(&mut o.source_csm, "CSMをソースに使う")
                        .reset_value(&mut o.source_csm, od.source_csm);
                    ui.checkbox(
                        &mut o.source_main_depth,
                        "MainViewDepthBufferをソースに使う",
                    )
                    .reset_value(&mut o.source_main_depth, od.source_main_depth);
                    ui.collapsing("キャッシュ維持", |ui| {
                        let available =
                            o.enabled && o.source_main_depth && o.mapping == Mapping::FullDisk;
                        ui.add_enabled_ui(available, |ui| {
                            ui.checkbox(&mut o.preserve_cache, "キャッシュ維持を有効にする")
                                .reset_value(&mut o.preserve_cache, od.preserve_cache);
                            ui.add_enabled(
                                o.preserve_cache,
                                egui::Slider::new(&mut o.history_push_speed, 0.0..=500.0)
                                    .text("画面内の深度押し込み速度 m/s"),
                            )
                            .reset_value(&mut o.history_push_speed, od.history_push_speed);
                        });
                        ui.label("Full DiskのMainViewDepthBuffer履歴を維持します");
                    });
                    ui.collapsing("バイアス", |ui| {
                        ui.add_enabled_ui(o.source_main_depth, |ui| {
                            ui.checkbox(&mut o.caster_bias, "MainViewDepthのキャスターバイアス")
                                .reset_value(&mut o.caster_bias, od.caster_bias);
                            ui.add_enabled(
                                o.caster_bias,
                                egui::Slider::new(&mut o.caster_bias_constant, 0.0..=1024.0)
                                    .logarithmic(true)
                                    .text("固定押し込み m"),
                            )
                            .reset_value(&mut o.caster_bias_constant, od.caster_bias_constant);
                            ui.add_enabled(
                                o.caster_bias,
                                egui::Slider::new(&mut o.caster_bias_scale, 0.0..=16.0)
                                    .text("セル寸法補正の倍率"),
                            )
                            .reset_value(&mut o.caster_bias_scale, od.caster_bias_scale);
                            ui.add_enabled(
                                o.caster_bias,
                                egui::Slider::new(&mut o.caster_bias_limit, 0.0..=4096.0)
                                    .logarithmic(true)
                                    .text("キャスターバイアス上限 m"),
                            )
                            .reset_value(&mut o.caster_bias_limit, od.caster_bias_limit);
                        });
                        ui.add(
                            egui::Slider::new(&mut o.receiver_bias, 0.0..=32.0)
                                .text("受光側の深度バイアス m"),
                        )
                        .reset_value(&mut o.receiver_bias, od.receiver_bias);
                    });
                    match o.mapping {
                        Mapping::FullDisk => {
                            ui.add(
                                egui::Slider::new(&mut o.outer_radius, 128.0..=16000.0)
                                    .logarithmic(true)
                                    .text("外半径 m"),
                            )
                            .reset_value(&mut o.outer_radius, od.outer_radius);
                            ui.checkbox(&mut o.inner_follow_csm, "内半径をCSM距離に合わせる")
                                .reset_value(&mut o.inner_follow_csm, od.inner_follow_csm);
                            ui.add_enabled(
                                !o.inner_follow_csm,
                                egui::Slider::new(&mut o.inner_radius, 0.0..=15999.0)
                                    .text("内半径 m"),
                            )
                            .reset_value(&mut o.inner_radius, od.inner_radius);
                            ui.label(format!(
                                "半径方向のワールド範囲: {:.0} ～ {:.0} m",
                                o.effective_inner(csm_distance),
                                o.outer_radius
                            ));
                        }
                        Mapping::ViewFitted => {
                            ui.add(
                                egui::Slider::new(&mut o.distance, 128.0..=16000.0)
                                    .logarithmic(true)
                                    .text("ビュー適合の最遠距離 m"),
                            )
                            .reset_value(&mut o.distance, od.distance);
                            ui.label(format!(
                                "円錐の半開き角: {:.1}°",
                                projection.alpha.to_degrees()
                            ));
                            ui.label(format!(
                                "視線とライトの角度: {:.1}°",
                                projection.beta.to_degrees()
                            ));
                            ui.label(format!(
                                "角度範囲: {:.1}°",
                                2.0 * projection.half_angle.to_degrees()
                            ));
                        }
                    }
                    for (axis, label) in ["角度方向の解像度", "半径方向の解像度"]
                        .into_iter()
                        .enumerate()
                    {
                        egui::ComboBox::from_label(label)
                            .selected_text(format!("{} テクセル", o.size[axis]))
                            .show_ui(ui, |ui| {
                                for size in [256, 512, 1024, 2048, 3072, 4096] {
                                    ui.selectable_value(&mut o.size[axis], size, size.to_string());
                                }
                            })
                            .response
                            .reset_value(&mut o.size[axis], od.size[axis]);
                    }
                    ui.checkbox(&mut o.pcf, "PCF")
                        .reset_value(&mut o.pcf, od.pcf);
                    ui.collapsing("デバッグ", |ui| {
                        ui.checkbox(
                            &mut o.surface_grid,
                            "サーフェイスのテクセル格子（16テクセル間隔）",
                        )
                        .reset_value(&mut o.surface_grid, od.surface_grid);
                        ui.checkbox(&mut o.world_debug, "ワールド空間に投影範囲を表示")
                            .reset_value(&mut o.world_debug, od.world_debug);
                        ui.add_enabled_ui(o.world_debug, |ui| {
                            ui.checkbox(&mut o.xray, "深度テスト無効")
                                .reset_value(&mut o.xray, od.xray);
                            ui.add(
                                egui::Slider::new(&mut o.offset, -16000.0..=16000.0)
                                    .text("表示オフセット m（光の進行方向）"),
                            )
                            .reset_value(&mut o.offset, od.offset);
                        });
                        ui.checkbox(&mut o.overlay, "画面上に表示")
                            .reset_value(&mut o.overlay, od.overlay);
                        ui.add_enabled_ui(o.overlay, |ui| {
                            ui.add(egui::Slider::new(&mut o.scale, 0.5..=3.0).text("表示スケール"))
                                .reset_value(&mut o.scale, od.scale);
                            ui.radio_value(&mut o.projected, true, "投影形状")
                                .reset_value(&mut o.projected, od.projected);
                            ui.radio_value(&mut o.projected, false, "2Dテクスチャ")
                                .reset_value(&mut o.projected, od.projected);
                        });
                        ui.checkbox(&mut o.grid, "デバッグ表示のテクセル格子（16テクセル間隔）")
                            .reset_value(&mut o.grid, od.grid);
                    });
                });
            });
        ui.collapsing("Sky", |ui| {
            ui.add(egui::Slider::new(&mut self.session.settings.sky, 0.0..=4.0).text("SkyLight"))
                .reset_value(&mut self.session.settings.sky, defaults.settings.sky);
            ui.checkbox(&mut self.session.settings.specular, "Specular IBL")
                .reset_value(
                    &mut self.session.settings.specular,
                    defaults.settings.specular,
                );
            ui.checkbox(&mut self.session.settings.atmosphere_fog, "大気散乱フォグ")
                .reset_value(
                    &mut self.session.settings.atmosphere_fog,
                    defaults.settings.atmosphere_fog,
                );
            ui.add_enabled(
                !self.session.camera_locked,
                egui::Checkbox::new(&mut self.session.settings.animate, "太陽を動かす"),
            )
            .reset_value(
                &mut self.session.settings.animate,
                defaults.settings.animate,
            );
        });
        super::ao_ui::show(
            ui,
            &mut self.session.settings.ao,
            &defaults.settings.ao,
            self.renderer.ao.size,
            self.renderer.ao.resource_bytes(),
            self.renderer.ao.inspection_snapshot(),
        );
        ui.collapsing("Volumetric Fog", |ui| {
            let o = &mut self.session.settings.fog;
            let od = defaults.settings.fog;
            ui.checkbox(&mut o.enabled, "有効")
                .reset_value(&mut o.enabled, od.enabled);
            ui.checkbox(&mut o.shadow, "太陽光を遮蔽")
                .reset_value(&mut o.shadow, od.shadow);
            if o.shadow && !self.session.settings.polar.enabled {
                ui.small("シャドウ → PolarShadowCacheの有効化が必要です");
            }
            ui.small("PSCで選択中のマッピングを使用します");
            ui.add(
                egui::Slider::new(&mut o.density, 0.0..=0.001)
                    .text("消散係数 1/m")
                    .max_decimals(6),
            )
            .reset_value(&mut o.density, od.density);
            ui.add(
                egui::Slider::new(&mut o.distance, 128.0..=16000.0)
                    .logarithmic(true)
                    .text("最大距離 m"),
            )
            .reset_value(&mut o.distance, od.distance);
            ui.add(egui::Slider::new(&mut o.anisotropy, 0.0..=0.9).text("異方性 g"))
                .reset_value(&mut o.anisotropy, od.anisotropy);
            egui::ComboBox::from_label("ステップ数")
                .selected_text(o.steps.to_string())
                .show_ui(ui, |ui| {
                    for n in [8, 16, 32] {
                        ui.selectable_value(&mut o.steps, n, n.to_string());
                    }
                })
                .response
                .reset_value(&mut o.steps, od.steps);
            egui::ComboBox::from_label("計算解像度")
                .selected_text(format!("縦横1/{}", o.divisor))
                .show_ui(ui, |ui| {
                    for n in [2, 4, 8] {
                        ui.selectable_value(&mut o.divisor, n, format!("縦横1/{n}"));
                    }
                })
                .response
                .reset_value(&mut o.divisor, od.divisor);
            ui.small(
                "均一密度・単一散乱。キャッシュは1比較/ステップ、SkyLight散乱・履歴再利用は未対応",
            );
        });
        let mut focus_cluster = false;
        egui::CollapsingHeader::new("Scene")
            .default_open(true)
            .show(ui, |ui| {
                egui::CollapsingHeader::new("Clustered Mesh")
                    .default_open(true)
                    .show(ui, |ui| {
                        ui.checkbox(&mut self.session.settings.model_enabled, "モデルを表示").reset_value(&mut self.session.settings.model_enabled, defaults.settings.model_enabled);
                        ui.checkbox(&mut self.session.settings.model_terrain_snap, "Terrain表面に配置").reset_value(&mut self.session.settings.model_terrain_snap, defaults.settings.model_terrain_snap);
                        if self.session.settings.model_terrain_snap {
                            ui.small("底面中央を地形のXZ原点に合わせます（モデル全体を平行移動）");
                            ui.add(egui::Slider::new(&mut self.session.settings.model_height_offset, -100.0..=100.0).text("高さオフセット m")).reset_value(&mut self.session.settings.model_height_offset, defaults.settings.model_height_offset);
                        }
                        let modes=["通常","頂点法線","面法線","接線","UV0 グリッド","頂点カラー0","属性構成","頂点データ量","クラスタID","マテリアルID"];
                        egui::ComboBox::from_label("デバッグサーフェイス").selected_text(modes[self.session.settings.model_surface as usize]).show_ui(ui,|ui| {
                            for (i,name) in modes.iter().enumerate() {ui.selectable_value(&mut self.session.settings.model_surface,i as u32,*name);}
                        }).response.reset_value(&mut self.session.settings.model_surface, defaults.settings.model_surface);
                        if self.session.settings.model_surface!=0 {ui.small("欠落属性は紫の格子で表示。照明・露出・フォグは適用しません");}
                        ui.label("配布サンプル");
                        if self.model_samples.is_empty() {
                            ui.small("サンプル一覧を読み込み中");
                        } else {
                            let selected =
                                self.model_sample_selected.min(self.model_samples.len() - 1);
                            egui::ComboBox::from_id_salt("model_sample")
                                .selected_text(&self.model_samples[selected].name)
                                .show_ui(ui, |ui| {
                                    for (i, sample) in self.model_samples.iter().enumerate() {
                                        ui.selectable_value(
                                            &mut self.model_sample_selected,
                                            i,
                                            &sample.name,
                                        );
                                    }
                                }).response.reset_value(&mut self.model_sample_selected, super::MODEL_SAMPLE_SELECTED);
                            let sample = &self.model_samples[self.model_sample_selected];
                            if sample.available {
                                ui.small(format!(
                                    "{:.2} MiB · {}",
                                    sample.bytes as f64 / 1048576.,
                                    sample.license
                                ));
                            }
                            if sample.local_only {
                                ui.small("ローカルプレビュー用。公開配布の許諾は未確認");
                            }
                            if ui
                                .add_enabled(
                                    sample.available && !self.model_loading,
                                    egui::Button::new("サンプルを読み込む"),
                                )
                                .clicked()
                            {
                                self.model_sample_requested = Some(self.model_sample_selected);
                            }
                            ui.collapsing("サンプルの出典", |ui| {
                                ui.label(&sample.attribution);
                            });
                        }
                        if !self.model_catalog_error.is_empty() {
                            ui.label(&self.model_catalog_error);
                        }
                        ui.separator();
                        if ui
                            .add_enabled(
                                !self.model_loading,
                                egui::Button::new("ローカルモデルを開く…"),
                            )
                            .clicked()
                        {
                            self.model_open_requested = true;
                        }
                        ui.collapsing("cmeshオフライン変換", |ui| {
                            ui.small("入力・ライセンス・保存先はOSのファイル選択で指定します");
                            ui.add(
                                egui::Slider::new(&mut self.convert_target_meshlets, 1..=192)
                                    .logarithmic(true)
                                    .text("集約Meshlet数"),
                            ).reset_value(&mut self.convert_target_meshlets, super::CONVERT_TARGET_MESHLETS);
                            ui.add(
                                egui::Slider::new(&mut self.convert_ratio, 0.1..=1.)
                                    .text("形状削減の目標比率"),
                            ).reset_value(&mut self.convert_ratio, super::CONVERT_RATIO);
                            egui::ComboBox::from_label("ライセンス文字コード")
                                .selected_text(if self.convert_encoding == 0 {
                                    "UTF-8"
                                } else {
                                    "Windows-1252"
                                })
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut self.convert_encoding, 0, "UTF-8");
                                    ui.selectable_value(
                                        &mut self.convert_encoding,
                                        1,
                                        "Windows-1252",
                                    );
                                }).response.reset_value(&mut self.convert_encoding, super::CONVERT_ENCODING);
                            #[cfg(target_arch = "wasm32")]
                            {
                                ui.add(
                                    egui::DragValue::new(&mut self.convert_port)
                                        .range(1024..=65535)
                                        .prefix("ポート "),
                                ).reset_value(&mut self.convert_port, super::CONVERT_PORT);
                                ui.small("先にmesh-converter serveを起動してください");
                                if ui
                                    .add_enabled(
                                        !self.convert_busy,
                                        egui::Button::new("変換ツールに接続"),
                                    )
                                    .clicked()
                                {
                                    self.convert_requested = Some("connect");
                                }
                            }
                            if ui
                                .add_enabled(!self.convert_busy, egui::Button::new("モデルを変換…"))
                                .clicked()
                            {
                                self.convert_requested = Some("convert");
                            }
                            if ui
                                .add_enabled(
                                    self.convert_ready && !self.convert_busy && !self.model_loading,
                                    egui::Button::new("生成したcmeshを読み込む"),
                                )
                                .clicked()
                            {
                                self.convert_requested = Some("load");
                            }
                            if self.convert_busy {
                                ui.spinner();
                            }
                            if !self.convert_message.is_empty() {
                                ui.label(&self.convert_message);
                            }
                        });
                        if !self.model_status.is_empty() {
                            ui.label(&self.model_status);
                        }
                        ui.checkbox(&mut self.session.auto_frame_model, "読み込み後にモデル全体を見る").reset_value(&mut self.session.auto_frame_model, defaults.auto_frame_model);
                        if ui.button("モデル全体を見る").clicked() {
                            self.frame_model();
                        }
                        if let Some(model) = &self.renderer.clustered {
                            ui.label(&model.summary);
                            ui.collapsing("頂点・GPUリソース情報",|ui| {ui.label(&model.resources);ui.small("UV・カラー・接線は存在するクラスタだけ保存。カラーはリニアRGBA8、接線はOct8×2と向きの符号。通常PBRの頂点カラー乗算・ノーマルマップは未対応");});
                            if !model.wire.error.is_empty() {
                                ui.label(&model.wire.error);
                            }
                            ui.checkbox(&mut self.session.settings.model_isolate, "指定クラスタのみ表示").reset_value(&mut self.session.settings.model_isolate, defaults.settings.model_isolate);
                            let last = model.chunks.len().saturating_sub(1) as u32;
                            self.session.settings.model_cluster = self.session.settings.model_cluster.min(last);
                            ui.add(
                                egui::Slider::new(&mut self.session.settings.model_cluster, 0..=last)
                                    .text("クラスタ番号"),
                            ).reset_value(&mut self.session.settings.model_cluster, defaults.settings.model_cluster);
                            ui.horizontal(|ui| {
                                if ui
                                    .add_enabled(
                                        self.session.settings.model_cluster > 0,
                                        egui::Button::new("前へ (-1)"),
                                    )
                                    .clicked()
                                {
                                    self.session.settings.model_cluster -= 1;
                                }
                                if ui
                                    .add_enabled(
                                        self.session.settings.model_cluster < last,
                                        egui::Button::new("次へ (+1)"),
                                    )
                                    .clicked()
                                {
                                    self.session.settings.model_cluster += 1;
                                }
                            });
                            let chunk = &model.chunks[self.session.settings.model_cluster as usize];
                            ui.label(format!(
                                "{} / {} · {} Tri · {} vertices",
                                self.session.settings.model_cluster,
                                last,
                                chunk.index_count / 3,
                                chunk.vertex_count
                            ));
                            ui.label(format!(
                                "材質 #{}: {}",
                                chunk.material_slot,
                                model.material_names[chunk.material_slot as usize]
                            ));
                            ui.label(chunk.layout.describe());
                            ui.small(format!("属性マスク {:#05b} · 位置量子化 {:.6} m · 16bit IB",chunk.layout.attribute_mask,chunk.step));
                            let extent = glam::Vec3::from_array(chunk.max)
                                - glam::Vec3::from_array(chunk.min);
                            ui.label(format!(
                                "AABB {:.2} × {:.2} × {:.2} m",
                                extent.x, extent.y, extent.z
                            ));
                            if ui.button("選択クラスタを見る").clicked() {
                                focus_cluster = true;
                            }
                            ui.collapsing("出典・ライセンス", |ui| {
                                ui.label(&model.attribution);
                            });
                        } else {
                            ui.label("サンプルまたは.cmesh/.cmeshmatを選択してください");
                        }
                    });
                ui.collapsing("地形", |ui| {
                    ui.checkbox(&mut self.session.settings.terrain_enabled, "地形を表示").reset_value(&mut self.session.settings.terrain_enabled, defaults.settings.terrain_enabled);
                    ui.add(egui::DragValue::new(&mut self.session.settings.seed).prefix("シード ")).reset_value(&mut self.session.settings.seed, defaults.settings.seed);
                    ui.add(
                        egui::Slider::new(&mut self.session.settings.amplitude, 0.0..=4000.0)
                            .text("標高振幅"),
                    ).reset_value(&mut self.session.settings.amplitude, defaults.settings.amplitude);
                    ui.add(
                        egui::Slider::new(&mut self.session.settings.mountain_scale, 100.0..=10000.0)
                            .text("山スケール"),
                    ).reset_value(&mut self.session.settings.mountain_scale, defaults.settings.mountain_scale);
                    egui::ComboBox::from_label("タイル密度")
                        .selected_text(self.session.settings.density.to_string())
                        .show_ui(ui, |ui| {
                            for n in [4, 8, 16, 32, 64] {
                                ui.selectable_value(&mut self.session.settings.density, n, n.to_string());
                            }
                        }).response.reset_value(&mut self.session.settings.density, defaults.settings.density);
                    ui.add(
                        egui::Slider::new(&mut self.session.settings.radius, 128.0..=16000.0)
                            .logarithmic(true)
                            .text("カバー半径"),
                    ).reset_value(&mut self.session.settings.radius, defaults.settings.radius);
                    ui.checkbox(&mut self.session.settings.snap, "グリッドスナップ").reset_value(&mut self.session.settings.snap, defaults.settings.snap);
                    ui.checkbox(&mut self.session.settings.constant_albedo, "固定アルベド").reset_value(&mut self.session.settings.constant_albedo, defaults.settings.constant_albedo);
                    for (i, name) in ["R", "G", "B"].iter().enumerate() {
                        ui.add(
                            egui::Slider::new(&mut self.session.settings.albedo[i], 0.0..=1.0).text(*name),
                        ).reset_value(&mut self.session.settings.albedo[i], defaults.settings.albedo[i]);
                    }
                    ui.add(
                        egui::Slider::new(&mut self.session.settings.roughness, 0.04..=1.0)
                            .text("ラフネス"),
                    ).reset_value(&mut self.session.settings.roughness, defaults.settings.roughness);
                    ui.add(
                        egui::Slider::new(&mut self.session.settings.metallic, 0.0..=1.0)
                            .text("メタリック"),
                    ).reset_value(&mut self.session.settings.metallic, defaults.settings.metallic);
                });
                ui.collapsing("Primitive", |ui| {
                    let o = &mut self.session.settings.primitives;
 let od=defaults.settings.primitives;
                    ui.checkbox(&mut o.enabled, "検証用の柱を表示").reset_value(&mut o.enabled, od.enabled);
                    ui.add(
                        egui::Slider::new(&mut o.side, 2000.0..=32000.0).text("配置領域の一辺 m"),
                    ).reset_value(&mut o.side, od.side);
                    ui.add(egui::Slider::new(&mut o.height, 100.0..=8000.0).text("柱の高さ m")).reset_value(&mut o.height, od.height);
                    ui.add(egui::Slider::new(&mut o.width, 50.0..=2000.0).text("柱の幅 m")).reset_value(&mut o.width, od.width);
                    for (i, label) in ["アルベド R", "アルベド G", "アルベド B"]
                        .iter()
                        .enumerate()
                    {
                        ui.add(egui::Slider::new(&mut o.albedo[i], 0.0..=1.0).text(*label)).reset_value(&mut o.albedo[i], od.albedo[i]);
                    }
                    ui.add(egui::Slider::new(&mut o.roughness, 0.04..=1.0).text("ラフネス")).reset_value(&mut o.roughness, od.roughness);
                    ui.add(egui::Slider::new(&mut o.metallic, 0.0..=1.0).text("メタリック")).reset_value(&mut o.metallic, od.metallic);
                    ui.small("ワールド原点を中心とした4辺中央に固定配置。地形のカバー半径とは独立");
                    ui.label("4インスタンス・1共有メッシュ・12 Tri/本・各パス最大1 Draw");
                });
                ui.collapsing("樹木", |ui| {
                    ui.checkbox(&mut self.session.settings.trees, "樹木を表示").reset_value(&mut self.session.settings.trees, defaults.settings.trees);
                    ui.add(
                        egui::Slider::new(&mut self.session.settings.tree_density, 0.0..=1.0).text("密度"),
                    ).reset_value(&mut self.session.settings.tree_density, defaults.settings.tree_density);
                    ui.add(
                        egui::Slider::new(&mut self.session.settings.tree_budget, 1..=8)
                            .text("生成チャンク数"),
                    ).reset_value(&mut self.session.settings.tree_budget, defaults.settings.tree_budget);
                    let leaf_lod = if self.session.modeler {
                        &mut self.session.modeler_leaf_lod
                    } else { &mut self.session.settings.leaf_lod };
                    egui::ComboBox::from_label("枝葉LOD")
                        .selected_text(if *leaf_lod < 0 {
                            "自動".into()
                        } else {
                            format!("LOD{}固定", *leaf_lod)
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(leaf_lod, -1, "自動");
                            for lod in 0..4 {
                                ui.selectable_value(
                                    leaf_lod,
                                    lod,
                                    format!("LOD{lod}固定"),
                                );
                            }
                        }).response.reset_value(leaf_lod, if self.session.modeler { defaults.modeler_leaf_lod } else { defaults.settings.leaf_lod });
                    egui::ComboBox::from_label("樹木デバッグ")
                        .selected_text(
                            ["通常表示", "幹LOD", "チャンク", "Draw", "枝葉LOD"]
                                [self.session.settings.tree_debug as usize],
                        )
                        .show_ui(ui, |ui| {
                            for (i, n) in ["通常表示", "幹LOD", "チャンク", "Draw", "枝葉LOD"]
                                .iter()
                                .enumerate()
                            {
                                ui.selectable_value(&mut self.session.settings.tree_debug, i as u32, *n);
                            }
                        }).response.reset_value(&mut self.session.settings.tree_debug, defaults.settings.tree_debug);
                    ui.label(&self.renderer.foliage.stats);
                });
            });
        if focus_cluster {
            self.frame_selected_cluster();
        }
        ui.collapsing("デバッグ", |ui| {
            egui::ComboBox::from_label("メインビュー")
                .selected_text(
                    ["通常表示", "RawDepth", "LinearDepth"][self.session.settings.debug as usize],
                )
                .show_ui(ui, |ui| {
                    for (i, n) in ["通常表示", "RawDepth", "LinearDepth"].iter().enumerate() {
                        ui.selectable_value(&mut self.session.settings.debug, i as u32, *n);
                    }
                })
                .response
                .reset_value(&mut self.session.settings.debug, defaults.settings.debug);
            ui.add(
                egui::Slider::new(&mut self.session.settings.linear_distance, 1.0..=16000.0)
                    .logarithmic(true)
                    .text("正規化距離 m"),
            )
            .reset_value(
                &mut self.session.settings.linear_distance,
                defaults.settings.linear_distance,
            );
            ui.checkbox(&mut self.session.settings.normals, "法線")
                .reset_value(
                    &mut self.session.settings.normals,
                    defaults.settings.normals,
                );
            ui.checkbox(&mut self.session.settings.tile_colors, "タイル色分け")
                .reset_value(
                    &mut self.session.settings.tile_colors,
                    defaults.settings.tile_colors,
                );
            ui.checkbox(
                &mut self.session.settings.height_colors,
                "Height Clipmap色分け",
            )
            .reset_value(
                &mut self.session.settings.height_colors,
                defaults.settings.height_colors,
            );
            ui.checkbox(
                &mut self.session.settings.height_grid,
                "HeightMap 16テクセル格子",
            )
            .reset_value(
                &mut self.session.settings.height_grid,
                defaults.settings.height_grid,
            );
            ui.checkbox(
                &mut self.session.settings.shadow_debug,
                "Shadow Atlas RawDepth",
            )
            .reset_value(
                &mut self.session.settings.shadow_debug,
                defaults.settings.shadow_debug,
            );
            ui.checkbox(&mut self.session.settings.csm_colors, "CSM色分け")
                .reset_value(
                    &mut self.session.settings.csm_colors,
                    defaults.settings.csm_colors,
                );
            ui.checkbox(&mut self.session.settings.csm_grid, "CSMテクセル格子")
                .reset_value(
                    &mut self.session.settings.csm_grid,
                    defaults.settings.csm_grid,
                );
            ui.add(
                egui::Slider::new(&mut self.session.settings.grid_texels, 1.0..=64.0)
                    .text("CSM格子間隔"),
            )
            .reset_value(
                &mut self.session.settings.grid_texels,
                defaults.settings.grid_texels,
            );
            ui.checkbox(&mut self.session.settings.shadow_mask, "Shadow可視率")
                .reset_value(
                    &mut self.session.settings.shadow_mask,
                    defaults.settings.shadow_mask,
                );
            ui.checkbox(&mut self.session.settings.sky_debug, "Sky Octahedral")
                .reset_value(
                    &mut self.session.settings.sky_debug,
                    defaults.settings.sky_debug,
                );
            ui.checkbox(&mut self.session.settings.specular_debug, "GGX Octahedral")
                .reset_value(
                    &mut self.session.settings.specular_debug,
                    defaults.settings.specular_debug,
                );
            ui.add(egui::Slider::new(&mut self.session.specular_mip, 0..=4).text("GGX Mip"))
                .reset_value(&mut self.session.specular_mip, defaults.specular_mip);
        });
        ui.collapsing("構成情報", |ui| {
            ui.label(&self.adapter);
            ui.label(format!(
                "描画 {}×{}",
                self.renderer.size[0], self.renderer.size[1]
            ));
            ui.label(format!("Height更新 {}サンプル", self.renderer.samples));
            ui.label("FP16 Height Clipmap・共有IB・VBなし");
            ui.label("Reversed Z / HDR / CSM 4×1024²");
        });
    }
}
