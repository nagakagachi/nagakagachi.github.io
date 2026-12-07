//! パラメータの右クリック操作。既定値の定義は呼び出し元のDefaultと共有する。
pub(super) trait ResetResponse {
    fn reset_value<T: Clone + PartialEq + Send + Sync + 'static>(
        self,
        value: &mut T,
        default: T,
    ) -> Self;
}
impl ResetResponse for egui::Response {
    fn reset_value<T: Clone + PartialEq + Send + Sync + 'static>(
        mut self,
        value: &mut T,
        default: T,
    ) -> Self {
        let mut reset = false;
        // スライダはdrag専用でsecondary_clickedを返さないため、包含矩形から判定する。
        let secondary = self.ctx.input(|i| {
            i.pointer.secondary_down() || i.pointer.button_released(egui::PointerButton::Secondary)
        });
        let key = self.id.with("parameter-before-context");
        if secondary && self.contains_pointer() {
            if let Some(previous) = self.ctx.data(|d| d.get_temp::<T>(key)) {
                *value = previous;
            }
        } else if !secondary {
            self.ctx.data_mut(|d| d.insert_temp(key, value.clone()));
        }
        let open = self.enabled()
            && self.contains_pointer()
            && self
                .ctx
                .input(|i| i.pointer.button_clicked(egui::PointerButton::Secondary));
        egui::Popup::context_menu(&self)
            .id(self.id.with("parameter-reset-menu"))
            .open_memory(if open {
                Some(egui::SetOpenCommand::Bool(true))
            } else {
                None
            })
            .show(|ui| {
                if ui
                    .add_enabled(*value != default, egui::Button::new("初期値に戻す"))
                    .clicked()
                {
                    *value = default;
                    reset = true;
                    ui.close();
                }
            });
        // 通常操作と同じ変更通知を返し、プリセット更新などの後処理を省略しない。
        if reset {
            self.mark_changed();
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn context_menu_resets_value_and_reports_change() {
        let ctx = egui::Context::default();
        let mut value = 0.75f32;
        let mut changed = false;
        let observed = std::cell::Cell::new(0.0);
        let rect = std::cell::Cell::new(egui::Rect::NOTHING);
        let mut frame = |events: Vec<egui::Event>| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(800., 600.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let response =
                            ui.add(egui::Slider::new(&mut value, 0.0..=1.0).text("value"));
                        rect.set(response.rect);
                        changed |= response.reset_value(&mut value, 0.25).changed();
                        observed.set(value);
                    });
                },
            )
        };
        let _ = frame(vec![]);
        let pos = rect.get().center();
        let pointer = |pos, button, pressed| egui::Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: Default::default(),
        };
        let _ = frame(vec![
            egui::Event::PointerMoved(pos),
            pointer(pos, egui::PointerButton::Secondary, true),
        ]);
        let _ = frame(vec![pointer(pos, egui::PointerButton::Secondary, false)]);
        let output = frame(vec![]);
        assert_eq!(observed.get(), 0.75, "右クリック自体では値が動かない");
        fn find(shape: &egui::epaint::Shape) -> Option<egui::Pos2> {
            match shape {
                egui::epaint::Shape::Text(t) if t.galley.job.text == "初期値に戻す" => {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                egui::epaint::Shape::Vec(v) => v.iter().find_map(find),
                _ => None,
            }
        }
        let menu = output
            .shapes
            .iter()
            .find_map(|s| find(&s.shape))
            .expect("右クリックメニュー");
        let _ = frame(vec![
            egui::Event::PointerMoved(menu),
            pointer(menu, egui::PointerButton::Primary, true),
        ]);
        let _ = frame(vec![pointer(menu, egui::PointerButton::Primary, false)]);
        drop(frame);
        assert_eq!(value, 0.25);
        assert!(changed);
    }
    #[test]
    fn combo_options_do_not_share_reset_popup() {
        let ctx = egui::Context::default();
        let mut value = 2u32;
        let rect = std::cell::Cell::new(egui::Rect::NOTHING);
        let mut frame = |events: Vec<egui::Event>| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(800., 600.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let response = egui::ComboBox::from_label("choice")
                            .selected_text(value.to_string())
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut value, 0, "zero");
                                ui.selectable_value(&mut value, 2, "two");
                            })
                            .response;
                        rect.set(response.rect);
                        response.reset_value(&mut value, 0);
                    });
                },
            )
        };
        let _ = frame(vec![]);
        let pos = rect.get().center();
        let event = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        let _ = frame(vec![egui::Event::PointerMoved(pos)]);
        let _ = frame(vec![event(true)]);
        let _ = frame(vec![event(false)]);
        let output = frame(vec![]);
        let texts: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::epaint::Shape::Text(t) => Some(t.galley.job.text.as_str()),
                _ => None,
            })
            .collect();
        assert!(texts.contains(&"zero"));
        assert!(texts.contains(&"two"));
        assert!(!texts.contains(&"初期値に戻す"));
    }
}
