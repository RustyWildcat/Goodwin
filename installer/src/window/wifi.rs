use std::{
    path::Path,
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
};

use eframe::egui::{self, RichText};

use super::{ACCENT, ERROR, action_bar, action_button, action_row, primary_action};
use crate::station::{
    Address,
    wifi::{self, Networks, Security},
};
mod list;

#[derive(Default)]
struct Form {
    index: Option<usize>,
    name: String,
    password: String,
    open: bool,
    error: Option<String>,
}

type Reply = Result<(Networks, Option<&'static str>), String>;

fn drag_handle(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(12.0, 16.0), egui::Sense::hover());
    for x in [-2.5, 2.5] {
        for y in [-5.0, 0.0, 5.0] {
            ui.painter()
                .circle_filled(rect.center() + egui::vec2(x, y), 1.4, super::MUTED);
        }
    }
}

fn priority_button(up: bool) -> impl egui::Widget {
    move |ui: &mut egui::Ui| {
        let label = if up {
            "Повысить приоритет"
        } else {
            "Понизить приоритет"
        };
        let icon = egui::Atom::custom(egui::IdSalt::new("priority_arrow"), egui::Vec2::splat(16.0));
        let response = ui.add(egui::Button::new(icon));
        let direction = egui::vec2(0.0, if up { -14.0 } else { 14.0 });
        ui.painter().arrow(
            response.rect.center() - direction * 0.5,
            direction,
            egui::Stroke::new(1.7_f32, ui.style().interact(&response).fg_stroke.color),
        );
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
        response.on_hover_text(label)
    }
}

#[derive(Default)]
pub(super) struct Editor {
    pub open: bool,
    started: bool,
    worker: Option<Receiver<Reply>>,
    saving: bool,
    networks: Option<Networks>,
    list: list::NetworkList,
    form: Option<Form>,
    dirty: bool,
    error: Option<String>,
    notice: Option<&'static str>,
}

impl Editor {
    pub fn saving(&self) -> bool {
        self.saving
    }

    pub fn probe(&mut self, ctx: &egui::Context, adb: Option<&Path>, address: &Address) {
        if !self.started {
            let adb = adb
                .map(Path::to_owned)
                .unwrap_or_else(crate::station::default_adb);
            self.request(ctx, &adb, address, None);
        }
    }

    fn request(
        &mut self,
        ctx: &egui::Context,
        adb: &Path,
        address: &Address,
        changes: Option<Networks>,
    ) {
        let (send, receive) = mpsc::channel();
        let (ctx, adb, address) = (ctx.clone(), adb.to_owned(), address.clone());
        self.started = true;
        self.saving = changes.is_some();
        self.worker = Some(receive);
        self.error = None;
        self.notice = None;
        thread::spawn(move || {
            let result = match changes {
                Some(changes) => wifi::save(&adb, &address, &changes)
                    .map(|(saved, message)| (saved, Some(message))),
                None => wifi::load(&adb, &address).map(|saved| (saved, None)),
            };
            let _ = send.send(result.map_err(|e| format!("{e:#}")));
            ctx.request_repaint();
        });
    }

    pub fn poll(&mut self) {
        let Some(worker) = &self.worker else { return };
        let result = match worker.try_recv() {
            Ok(reply) => reply,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("Проверка Wi-Fi прервалась.".into()),
        };
        self.worker = None;
        self.saving = false;
        match result {
            Ok((networks, notice)) => {
                self.notice = notice;
                self.dirty = false;
                self.networks = Some(networks);
            }
            Err(error) => self.error = Some(error),
        }
    }

    pub fn entry(&mut self, ui: &mut egui::Ui) {
        if ui.add(action_button("Сети Wi-Fi…")).clicked() {
            self.open = true;
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, adb: &Path, address: &Address) {
        if self.worker.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(if self.saving {
                    "Сохраняем сети…"
                } else {
                    "Проверяем конфигурацию Wi-Fi…"
                });
            });
            return;
        }
        if let Some(message) = self.notice {
            ui.label(RichText::new(message).color(ACCENT));
        }
        if let Some(error) = &self.error {
            ui.colored_label(ERROR, error);
        }
        if let Some(networks) = &mut self.networks {
            if let Some(form) = &mut self.form {
                if form.show(ui, networks, &mut self.dirty) {
                    self.form = None;
                }
                return;
            }
            if networks.rows.is_empty() {
                ui.label("Сохранённых сетей пока нет.");
            } else if networks.writable {
                ui.label("Перетащите сеть выше, чтобы повысить её приоритет.");
            }
            if !networks.writable {
                ui.label("Прошивка разрешает только просмотр.");
            }
            let controls = if self.dirty { 164.0 } else { 72.0 };
            let list_height =
                (ui.clip_rect().bottom() - ui.cursor().top() - controls).clamp(72.0, 216.0);
            let action = egui::ScrollArea::vertical()
                .id_salt("saved_wifi_networks")
                .max_height(list_height)
                .show(ui, |ui| self.list.show(ui, networks))
                .inner;
            match action {
                Some(list::Action::Move(from, to)) => {
                    networks.move_row(from, to);
                    self.dirty = true;
                    self.notice = None;
                }
                Some(list::Action::Edit(i)) => {
                    let row = &networks.rows[i];
                    self.form = Some(Form {
                        index: Some(i),
                        name: row.name.clone(),
                        open: row.security == Security::Open,
                        ..Default::default()
                    });
                }
                None => {}
            }
        }
        if !self.dirty {
            ui.separator();
        }
        let (refresh, back) = action_row(ui, |ui| {
            if self
                .networks
                .as_ref()
                .is_some_and(|networks| networks.writable)
                && ui.add(action_button("Добавить сеть")).clicked()
            {
                self.form = Some(Form::default());
            }
            let refresh = ui
                .add(action_button(if self.dirty {
                    "Отменить правки и обновить"
                } else {
                    "Обновить список"
                }))
                .clicked();
            let back = !self.dirty && ui.add(action_button("Назад")).clicked();
            (refresh, back)
        });
        if refresh {
            self.request(ui.ctx(), adb, address, None);
            return;
        }
        if back {
            *self = Self::default();
        }
        if !self.dirty {
            return;
        }
        ui.small(match address {
            Address::Usb(_) => "По USB установщик попросит Станцию применить сети сразу.",
            Address::Network { .. } => "При сетевом ADB новые настройки вступят в силу после перезапуска Wi-Fi или Станции.",
        });
        action_bar(ui, |ui| {
            if primary_action(ui, "Сохранить на Станции", true).clicked() {
                self.request(ui.ctx(), adb, address, self.networks.clone());
            } else if ui.add(action_button("Выйти без сохранения")).clicked() {
                *self = Self::default();
            }
        });
    }
}

impl Form {
    fn show(&mut self, ui: &mut egui::Ui, networks: &mut Networks, dirty: &mut bool) -> bool {
        let label = ui.label("Название сети (SSID)");
        ui.text_edit_singleline(&mut self.name)
            .labelled_by(label.id);
        ui.checkbox(&mut self.open, "Открытая сеть");
        if !self.open {
            let label = ui.label("Пароль Wi-Fi");
            ui.add(egui::TextEdit::singleline(&mut self.password).password(true))
                .labelled_by(label.id);
            if self.index.is_some() {
                ui.small("Оставьте поле пустым, чтобы сохранить пароль при прежнем имени сети.");
            }
        }
        if let Some(error) = &self.error {
            ui.colored_label(ERROR, error);
        }
        let (apply, cancel) = action_bar(ui, |ui| {
            (
                primary_action(ui, "Применить к списку", true).clicked(),
                ui.add(action_button("Отмена")).clicked(),
            )
        });
        if apply {
            let password = if self.open {
                String::new()
            } else {
                std::mem::take(&mut self.password)
            };
            match networks.edit(self.index, self.name.clone(), password, self.open) {
                Ok(()) => {
                    *dirty = networks.has_changes();
                    return true;
                }
                Err(e) => self.error = Some(e.to_string()),
            }
        }
        cancel
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window::tests::visible_text;

    #[test]
    fn a_long_network_list_keeps_the_actions_visible_at_minimum_window_size() {
        let profiles = (0..12)
            .map(|index| format!("PROFILE\t{index}\t0\topen\t\"Guest {index}\"\n"))
            .collect::<String>();
        let mut editor = Editor {
            networks: Some(
                wifi::parse(&format!("{profiles}GOODWIN_WIFI LIST writable 100-50")).unwrap(),
            ),
            ..Default::default()
        };
        let ctx = egui::Context::default();
        crate::window::configure(&ctx);
        let address = Address::Usb("mini1".into());
        let mut draw = || {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(460.0, 370.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    ui.add_space(150.0);
                    editor.show(ui, Path::new("adb"), &address);
                },
            )
        };
        draw();
        let output = draw();
        let add = visible_text(&output, "Добавить сеть").unwrap().0;
        let refresh = visible_text(&output, "Обновить список").unwrap().0;
        assert!((add.center().y - refresh.center().y).abs() < 2.0);
        let back = visible_text(&output, "Назад").unwrap().0;
        assert!((add.center().y - back.center().y).abs() < 2.0);
        assert!(visible_text(&output, "Guest 11").is_none());
    }

    #[test]
    fn network_rows_align_names_and_actions_at_both_window_widths() {
        let networks = wifi::parse("PROFILE\t0\t50\tpsk\t\"Home\"\nPROFILE\t1\t1\topen\t\"Much longer network name\"\nGOODWIN_WIFI LIST writable 100-50").unwrap();
        for width in [360.0, 508.0] {
            let ctx = egui::Context::default();
            crate::window::configure(&ctx);
            let mut list = list::NetworkList::default();
            let mut frame = || {
                ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width, 300.0),
                        )),
                        ..Default::default()
                    },
                    |ui| {
                        list.show(ui, &networks);
                    },
                )
            };
            frame();
            let output = frame();
            let labels = |name| {
                output
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        egui::Shape::Text(t) if t.galley.text() == name => {
                            Some(t.visual_bounding_rect())
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            };
            let edit = labels("Изменить");
            let home = labels("Home")[0];
            let priority = labels("Приоритет 50")[0];
            assert_eq!(edit.len(), 2);
            assert_eq!(edit[0].right(), edit[1].right());
            assert!(width - edit[0].right() < 30.0);
            assert!((priority.left() - home.left()).abs() < 2.0);
            assert!(
                (home.union(priority).center().y - edit[0].center().y).abs() < 3.0,
                "Text stack {home:?}, {priority:?} and action {:?} should share a center",
                edit[0]
            );
        }
    }

    #[test]
    fn dragging_the_lower_network_above_the_first_changes_the_saved_order() {
        let ctx = egui::Context::default();
        let address = Address::Usb("mini1".into());
        let mut editor = Editor {
            networks: Some(wifi::parse("PROFILE\t0\t10\tpsk\t\"Home\"\nPROFILE\t1\t0\topen\t\"Guest\"\nGOODWIN_WIFI LIST writable 100-50").unwrap()),
            ..Default::default()
        };
        let draw = |editor: &mut Editor, events| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(580.0, 470.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| editor.show(ui, Path::new("adb"), &address),
            )
        };
        draw(&mut editor, vec![]);
        let output = draw(&mut editor, vec![]);
        let home = visible_text(&output, "Home").unwrap().0.center();
        let guest = visible_text(&output, "Guest").unwrap().0.center();
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        let drag_to_home = |editor: &mut Editor| {
            draw(
                editor,
                vec![egui::Event::PointerMoved(guest), button(guest, true)],
            );
            draw(
                editor,
                vec![egui::Event::PointerMoved(guest + egui::vec2(10.0, 0.0))],
            );
            draw(editor, vec![egui::Event::PointerMoved(home)]);
        };
        drag_to_home(&mut editor);
        let outside = egui::pos2(home.x, 460.0);
        draw(
            &mut editor,
            vec![egui::Event::PointerMoved(outside), button(outside, false)],
        );
        assert!(!editor.dirty);
        drag_to_home(&mut editor);
        let preview = draw(&mut editor, vec![]);
        let gap = preview
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Rect(r)
                    if r.fill == crate::window::ACTIVE && r.stroke.color == ACCENT =>
                {
                    Some(r.rect)
                }
                _ => None,
            })
            .expect("show an insertion slot before release");
        assert!(gap.contains(home));
        for _ in 0..10 {
            draw(&mut editor, vec![]);
        }
        let shifted = draw(&mut editor, vec![]);
        assert!(visible_text(&shifted, "Home").unwrap().0.center().y > gap.bottom());
        assert!(!editor.dirty);
        draw(&mut editor, vec![button(home, false)]);
        assert!(editor.dirty);
        let rows = &editor.networks.unwrap().rows;
        assert_eq!(rows[0].name, "Guest");
        assert!(rows[0].priority > rows[1].priority);
    }
}
