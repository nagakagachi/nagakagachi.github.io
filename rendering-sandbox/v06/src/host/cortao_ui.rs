//! CORTAO固有の評価設定と、中心画素の解析UI。共通AOメニューへ方式固有の分岐を増やさない。
use super::reset::ResetResponse;
use crate::ambient_occlusion::{
    CortaoSettings,
    inspector::{InspectionSettings, Snapshot},
};
pub(super) fn show(
    ui: &mut egui::Ui,
    o: &mut CortaoSettings,
    defaults: &CortaoSettings,
    snapshot: Option<&Snapshot>,
) {
    ui.collapsing("CORTAO", |ui| {
        ui.small("16レイ / 24×24×16 LUT / 18 KiB");
        ui.collapsing("評価設定", |ui| {
            ui.add(
                egui::Slider::new(&mut o.max_screen_radius, 0.01..=0.5)
                    .text("画面高に対する半径上限"),
            )
            .reset_value(&mut o.max_screen_radius, defaults.max_screen_radius);
            ui.add(egui::Slider::new(&mut o.mip_bias, -8.0..=0.0).text("Mipバイアス"))
                .reset_value(&mut o.mip_bias, defaults.mip_bias);
            ui.add(egui::Slider::new(&mut o.max_slope, 1.0..=16.0).text("傾斜補正の上限"))
                .reset_value(&mut o.max_slope, defaults.max_slope);
            ui.add(
                egui::Slider::new(&mut o.backface_threshold, -1.0..=1.0).text("背面判定しきい値"),
            )
            .reset_value(&mut o.backface_threshold, defaults.backface_threshold);
            ui.add(egui::Slider::new(&mut o.backface_boost, 0.0..=1.0).text("背面の傾斜補強"))
                .reset_value(&mut o.backface_boost, defaults.backface_boost);
        });
        ui.collapsing("デバッグ", |ui| {
            inspection(
                ui,
                &mut o.inspection,
                &defaults.inspection,
                o.samples,
                snapshot,
            )
        });
    });
}
fn inspection(
    ui: &mut egui::Ui,
    o: &mut InspectionSettings,
    defaults: &InspectionSettings,
    count: u32,
    snapshot: Option<&Snapshot>,
) {
    ui.push_id("cortao-center-inspection", |ui| {
        ui.checkbox(&mut o.enabled, "中心ピクセルを解析")
            .reset_value(&mut o.enabled, defaults.enabled);
        ui.small("マゼンタの照準：AO解像度の中心1画素");
        ui.add_enabled_ui(o.enabled, |ui| {
            ui.checkbox(&mut o.freeze, "フリーズ（取得結果と座標を固定）")
                .reset_value(&mut o.freeze, defaults.freeze);

            let max = snapshot.map_or(count, |s| s.info[0]).max(1).min(64) as i32 - 1;
            let mut select = o.sample >= 0;
            if ui.checkbox(&mut select, "サンプルを個別選択").changed() {
                o.sample = if select { 0 } else { -1 };
            }
            if select {
                o.sample = o.sample.clamp(0, max);
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(o.sample > 0, egui::Button::new("前へ"))
                        .clicked()
                    {
                        o.sample -= 1;
                    }
                    ui.add(
                        egui::DragValue::new(&mut o.sample)
                            .range(0..=max)
                            .speed(0.1),
                    );
                    if ui
                        .add_enabled(o.sample < max, egui::Button::new("次へ"))
                        .clicked()
                    {
                        o.sample += 1;
                    }
                    ui.label("サンプル番号");
                });
            }
            ui.collapsing("表示", |ui| {
                ui.checkbox(&mut o.hemisphere, "半球グリッド")
                    .reset_value(&mut o.hemisphere, defaults.hemisphere);
                ui.checkbox(&mut o.samples, "取得点と接続線")
                    .reset_value(&mut o.samples, defaults.samples);
                ui.checkbox(&mut o.rejected, "棄却した取得点")
                    .reset_value(&mut o.rejected, defaults.rejected);
                ui.checkbox(&mut o.normals, "取得点の法線")
                    .reset_value(&mut o.normals, defaults.normals);
                ui.checkbox(&mut o.correction, "方向補正の前後")
                    .reset_value(&mut o.correction, defaults.correction);
                ui.checkbox(&mut o.caps, "円形遮蔽物の角度領域")
                    .reset_value(&mut o.caps, defaults.caps);
                ui.add(
                    egui::Slider::new(&mut o.scale, 0.1..=8.0)
                        .logarithmic(true)
                        .text("半球の表示倍率"),
                )
                .reset_value(&mut o.scale, defaults.scale);
                ui.add(
                    egui::Slider::new(&mut o.hidden_alpha, 0.0..=1.0).text("隠れた部分の不透明度"),
                )
                .reset_value(&mut o.hidden_alpha, defaults.hidden_alpha);
            });
            ui.collapsing("凡例と操作", |ui| {
                ui.small("フリーズ後はカメラを動かして横から観察できます。");
                ui.small("レイ：緑＝非遮蔽、赤＝遮蔽、黄＝選択サンプルの遮蔽");
                ui.small("取得点：水色＝採用、橙＝棄却。紫線＝方向補正。");
                ui.small("青い領域は受光半球上の角度表現です（実物の円盤ではありません）。");
            });
            egui::CollapsingHeader::new("取得結果")
                .default_open(true)
                .show(ui, |ui| {
                    let Some(s) = snapshot else {
                        ui.label("GPUの取得結果を待っています");
                        return;
                    };
                    if s.info[2] == 0 {
                        ui.label("中心画素は背景です。サーフェイスへ向けてください。");
                        return;
                    }
                    let p = s.world_center();
                    ui.label(format!(
                        "AO画素 ({}, {}) / {}×{}",
                        s.pixel[0], s.pixel[1], s.pixel[2], s.pixel[3]
                    ));
                    ui.label(format!(
                        "評価始点 XYZ {:.2} / {:.2} / {:.2} m",
                        p.x, p.y, p.z
                    ));
                    ui.label(format!(
                        "評価半径 {:.3} m・Raw AO {:.4}",
                        s.center_radius[3], s.normal_visibility[3]
                    ));
                    ui.horizontal(|ui| {
                        ui.label("遮蔽");
                        ui.monospace(format!("{:016b} ({}/16)", s.info[1], s.info[1].count_ones()));
                    });
                    let active = &s.samples[..s.info[0].min(64) as usize];
                    ui.label(format!(
                        "有効遮蔽物 {} / {}・新規遮蔽あり {}",
                        active.iter().filter(|p| p.mask[0] == 0).count(),
                        active.len(),
                        active.iter().filter(|p| p.mask[3] != 0).count()
                    ));
                    if o.sample >= 0 && (o.sample as usize) < active.len() {
                        let sample = &active[o.sample as usize];
                        let reason = match sample.mask[0] {
                            0 => "採用",
                            1 => "画面外",
                            2 => "背景",
                            3 => "半径外",
                            4 => "半球外",
                            5 => "投影不可",
                            _ => "距離ゼロ",
                        };
                        ui.label(format!(
                            "サンプル {}：{}・Mip {:.0}",
                            o.sample, reason, sample.position_mip[3]
                        ));
                        if sample.mask[0] == 0 {
                            ui.label(format!(
                                "傾斜補正 {:.3}・正規化円半径 {:.3}",
                                sample.direction_slope[3], sample.normal_radius[3]
                            ));
                            ui.horizontal(|ui| {
                                ui.label("遮蔽");
                                ui.monospace(format!("{:016b}", sample.mask[1]));
                            });
                            ui.horizontal(|ui| {
                                ui.label("新規");
                                ui.monospace(format!("{:016b}", sample.mask[3]));
                            });
                        }
                    }
                    ui.small("数値は非同期更新。フリーズ時に最後の取得結果へ揃います。");
                });
        });
    });
}
