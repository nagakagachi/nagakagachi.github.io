//! AO方式に共通する操作と、方式固有のパラメータを分離したインスペクタ。
use super::reset::ResetResponse;
use crate::ambient_occlusion::{AoDebug, AoMethod, AoSettings};
pub(super) fn show(
    ui: &mut egui::Ui,
    o: &mut AoSettings,
    defaults: &AoSettings,
    size: [u32; 2],
    bytes: u64,
    snapshot: Option<&crate::ambient_occlusion::inspector::Snapshot>,
) {
    egui::CollapsingHeader::new("Ambient Occlusion")
        .default_open(true)
        .show(ui, |ui| {
            ui.checkbox(&mut o.enabled, "有効（AO計算）")
                .reset_value(&mut o.enabled, defaults.enabled);
            ui.checkbox(&mut o.apply, "SkyLight Diffuseに適用")
                .reset_value(&mut o.apply, defaults.apply);
            egui::ComboBox::from_id_salt("ao-method")
                .selected_text(o.method.label())
                .show_ui(ui, |ui| {
                    for method in AoMethod::ALL {
                        ui.selectable_value(&mut o.method, method, method.label());
                    }
                })
                .response
                .reset_value(&mut o.method, defaults.method);
            ui.add(
                egui::Slider::new(&mut o.radius, 0.05..=10.)
                    .logarithmic(true)
                    .text("半径 m"),
            )
            .reset_value(&mut o.radius, defaults.radius);
            egui::ComboBox::from_id_salt("ao-resolution")
                .selected_text(if o.divisor == 1 {
                    "フル解像度"
                } else {
                    "縦横1/2"
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut o.divisor, 1, "フル解像度");
                    ui.selectable_value(&mut o.divisor, 2, "縦横1/2");
                })
                .response
                .reset_value(&mut o.divisor, defaults.divisor);
            ui.label(format!(
                "{} × {} · リソース {:.2} MiB",
                size[0],
                size[1],
                bytes as f64 / 1048576.
            ));
            ui.collapsing("サンプリング", |ui| {
                if o.method == AoMethod::Cortao {
                    ui.add(egui::Slider::new(&mut o.cortao.samples, 1..=64).text("深度サンプル数"))
                        .reset_value(&mut o.cortao.samples, defaults.cortao.samples);
                    ui.label(format!(
                        "最大{}深度サンプル / AOピクセル・16レイLUT",
                        o.cortao.samples
                    ));
                } else {
                    ui.add(egui::Slider::new(&mut o.sampling.slices, 1..=16).text("断面数"))
                        .reset_value(&mut o.sampling.slices, defaults.sampling.slices);
                    ui.add(egui::Slider::new(&mut o.sampling.steps, 1..=32).text("片側ステップ数"))
                        .reset_value(&mut o.sampling.steps, defaults.sampling.steps);
                    ui.label(format!(
                        "{} × 2方向 × {} = 最大{}深度サンプル / AOピクセル",
                        o.sampling.slices,
                        o.sampling.steps,
                        o.sampling.slices * 2 * o.sampling.steps
                    ));
                }
                ui.checkbox(
                    &mut o.sampling.jitter,
                    if o.method == AoMethod::Cortao {
                        "固定ジッター（参照ハッシュ）"
                    } else {
                        "固定ジッター（IGN）"
                    },
                )
                .reset_value(&mut o.sampling.jitter, defaults.sampling.jitter);
            });
            match o.method {
                AoMethod::Cortao => {
                    super::cortao_ui::show(ui, &mut o.cortao, &defaults.cortao, snapshot)
                }
                AoMethod::Gtao => {
                    ui.collapsing("GTAO", |ui| {
                        ui.add(
                            egui::Slider::new(&mut o.gtao.falloff, 0.05..=1.)
                                .text("距離減衰の割合"),
                        )
                        .reset_value(&mut o.gtao.falloff, defaults.gtao.falloff);
                    });
                }
                AoMethod::VisibilityBitmask => {
                    ui.collapsing("Visibility Bitmask", |ui| {
                        ui.add(
                            egui::Slider::new(&mut o.visibility_bitmask.thickness, 0.0..=5.)
                                .text("視線方向の厚み m"),
                        )
                        .reset_value(
                            &mut o.visibility_bitmask.thickness,
                            defaults.visibility_bitmask.thickness,
                        );
                        egui::ComboBox::from_id_salt("ao-vb-sectors")
                            .selected_text(format!("{} セクター", o.visibility_bitmask.sectors))
                            .show_ui(ui, |ui| {
                                for sectors in [8, 16, 32] {
                                    ui.selectable_value(
                                        &mut o.visibility_bitmask.sectors,
                                        sectors,
                                        format!("{sectors} セクター"),
                                    );
                                }
                            })
                            .response
                            .reset_value(
                                &mut o.visibility_bitmask.sectors,
                                defaults.visibility_bitmask.sectors,
                            );
                        ui.label("等角セクターの占有率。cos重みなし。");
                        ui.label("厚み0は遮蔽なし。距離減衰は使用しません。");
                    });
                }
            }
            ui.collapsing("空間フィルタ", |ui| {
                ui.checkbox(&mut o.filter, "有効")
                    .reset_value(&mut o.filter, defaults.filter);
                ui.add(egui::Slider::new(&mut o.filter_radius, 1..=3).text("半径 px"))
                    .reset_value(&mut o.filter_radius, defaults.filter_radius);
                ui.add(
                    egui::Slider::new(&mut o.filter_distance, 0.005..=1.)
                        .logarithmic(true)
                        .text("面からの許容距離 m"),
                )
                .reset_value(&mut o.filter_distance, defaults.filter_distance);
                ui.add(egui::Slider::new(&mut o.filter_normal_power, 1.0..=64.).text("法線の重み"))
                    .reset_value(&mut o.filter_normal_power, defaults.filter_normal_power);
            });
            ui.collapsing("全画面デバッグ", |ui| {
                egui::ComboBox::from_id_salt("ao-debug")
                    .selected_text(o.debug.label())
                    .show_ui(ui, |ui| {
                        for mode in [
                            AoDebug::None,
                            AoDebug::Raw,
                            AoDebug::Filtered,
                            AoDebug::Normals,
                        ] {
                            ui.selectable_value(&mut o.debug, mode, mode.label());
                        }
                    })
                    .response
                    .reset_value(&mut o.debug, defaults.debug);
                ui.label("法線：DepthBufferから復元した幾何法線");
                ui.label("白＝非遮蔽、黒＝遮蔽。露出・Tonemappingなし。");
                ui.label("計算OFF中は白表示。メインDepth表示を優先。");
            });
        });
}
