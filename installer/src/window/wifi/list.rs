use eframe::egui::{self, Align, Layout, Rect, RichText, Sense, Stroke, StrokeKind, UiBuilder};

use super::{Networks, Security, drag_handle, priority_button};
use crate::window::{ACCENT, ACTIVE, EDGE, MUTED, PAPER};

const ROW_HEIGHT: f32 = 54.0;

pub(super) enum Action {
    Move(usize, usize),
    Edit(usize),
}

#[derive(Clone, Copy)]
struct Drag {
    source: usize,
    grab_y: f32,
}

#[derive(Default)]
pub(super) struct NetworkList {
    drag: Option<Drag>,
}

impl NetworkList {
    pub fn show(&mut self, ui: &mut egui::Ui, networks: &Networks) -> Option<Action> {
        let count = networks.rows.len();
        if count == 0 {
            return None;
        }
        let size = egui::vec2(ui.available_width(), count as f32 * ROW_HEIGHT);
        let (bounds, _) = ui.allocate_exact_size(size, Sense::hover());
        let slot = |index: f32| {
            Rect::from_min_size(
                bounds.min + egui::vec2(0.0, index * ROW_HEIGHT),
                egui::vec2(bounds.width(), ROW_HEIGHT),
            )
        };
        let (pointer, released, cancel) = ui.input(|input| {
            (
                input.pointer.interact_pos(),
                input.pointer.primary_released(),
                input.key_pressed(egui::Key::Escape)
                    || !input.focused
                    || !(input.pointer.primary_down() || input.pointer.primary_released()),
            )
        });
        let drop_point = pointer.filter(|p| bounds.intersect(ui.clip_rect()).contains(*p));
        if cancel || (released && drop_point.is_none()) {
            self.drag = None;
        }
        if self.drag.is_some() && drop_point.is_none() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::NotAllowed);
        }
        let preview = self.drag.zip(drop_point).map(|(drag, pointer)| {
            let top = (pointer.y - drag.grab_y).clamp(bounds.top(), bounds.bottom() - ROW_HEIGHT);
            let target = ((top - bounds.top()) / ROW_HEIGHT).round() as usize;
            (drag.source, target.min(count - 1), top)
        });
        if let Some((_, target, _)) = preview {
            let placeholder = slot(target as f32).shrink2(egui::vec2(0.5, 2.0));
            ui.painter().rect(
                placeholder,
                8,
                ACTIVE,
                Stroke::new(1.5, ACCENT),
                StrokeKind::Inside,
            );
        }

        let mut action = None;
        for i in 0..count {
            let mut display = i;
            if let Some((source, target, _)) = preview {
                if i == source {
                    continue;
                }
                if source < i && i <= target {
                    display -= 1;
                }
                if target <= i && i < source {
                    display += 1;
                }
            }
            let y = ui.ctx().animate_value_with_time(
                ui.make_persistent_id(("wifi-slot", i)),
                display as f32,
                if preview.is_some() { 0.12 } else { 0.0 },
            );
            let rect = slot(y);
            if ui.is_rect_visible(rect) {
                let result = self.row(ui, networks, i, rect);
                if result.is_some() {
                    action = result;
                }
            }
        }
        if let Some((source, target, top)) = preview {
            // Inset the lifted card to keep the insertion outline visible even
            // when the pointer rests in the middle of the destination slot.
            let rect = Rect::from_min_size(
                egui::pos2(bounds.left() + 10.0, top + 4.0),
                egui::vec2(bounds.width() - 13.0, ROW_HEIGHT - 8.0),
            );
            ui.painter()
                .rect(rect, 7, PAPER, Stroke::new(1.0, ACCENT), StrokeKind::Inside);
            self.row(ui, networks, source, rect);
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            if released {
                self.drag = None;
                return (source != target).then_some(Action::Move(source, target));
            }
            if let Some(pos) = drop_point {
                // Ask the enclosing ScrollArea to reveal the next part of a long list.
                let edge =
                    Rect::from_center_size(pos, egui::vec2(1.0, ROW_HEIGHT)).intersect(bounds);
                if !ui.clip_rect().contains_rect(edge) {
                    ui.scroll_to_rect(edge, None);
                }
            }
            return None;
        }
        action
    }

    fn row(
        &mut self,
        ui: &mut egui::Ui,
        networks: &Networks,
        i: usize,
        rect: Rect,
    ) -> Option<Action> {
        let row = &networks.rows[i];
        let mut line = ui.new_child(
            UiBuilder::new()
                .id_salt(("wifi-row", i))
                .max_rect(rect.shrink2(egui::vec2(4.0, 0.0)))
                .layout(Layout::right_to_left(Align::Center)),
        );
        line.spacing_mut().item_spacing.x = 6.0;
        let mut action = None;
        if networks.writable {
            if line
                .add_enabled(
                    row.security != Security::Other,
                    egui::Button::new("Изменить"),
                )
                .on_disabled_hover_text("Для этого типа защиты можно менять приоритет")
                .clicked()
            {
                action = Some(Action::Edit(i));
            }
            if line
                .add_enabled(i + 1 < networks.rows.len(), priority_button(false))
                .clicked()
            {
                action = Some(Action::Move(i, i + 1));
            }
            if line.add_enabled(i > 0, priority_button(true)).clicked() {
                action = Some(Action::Move(i, i - 1));
            }
        }
        let left = line.available_rect_before_wrap();
        let mut details = line.new_child(
            UiBuilder::new()
                .max_rect(left)
                .layout(Layout::left_to_right(Align::Center)),
        );
        if networks.writable {
            drag_handle(&mut details);
        }
        details.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            let text_height = ui.text_style_height(&egui::TextStyle::Body)
                + ui.text_style_height(&egui::TextStyle::Small)
                + ui.spacing().item_spacing.y;
            ui.add_space(((rect.height() - text_height) * 0.5).max(0.0));
            ui.add(egui::Label::new(RichText::new(&row.name).strong()).truncate())
                .on_hover_text(&row.name);
            ui.add(
                egui::Label::new(
                    RichText::new(format!("Приоритет {}", row.priority))
                        .small()
                        .color(MUTED),
                )
                .truncate(),
            );
        });
        if networks.writable {
            let grip = ui
                .interact(left, ui.make_persistent_id(("wifi-grip", i)), Sense::drag())
                .on_hover_cursor(egui::CursorIcon::Grab);
            if grip.drag_started()
                && let Some(origin) = ui.input(|input| input.pointer.press_origin())
            {
                self.drag = Some(Drag {
                    source: i,
                    grab_y: origin.y - rect.top(),
                });
                ui.ctx().request_repaint();
            }
        }
        if self.drag.is_none() && i + 1 < networks.rows.len() {
            ui.painter().line_segment(
                [rect.left_bottom(), rect.right_bottom()],
                Stroke::new(1.0, EDGE),
            );
        }
        action
    }
}
