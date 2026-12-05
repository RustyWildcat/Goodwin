use std::{
    net::IpAddr,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
    time::{Duration, Instant},
};

use eframe::egui::{self, Color32, RichText};
mod wifi;

use crate::{
    discovery::{self, Station},
    package::Source,
    station::{self, Address, CheckedStation, InstallIssue, InstallStage, Installed, Model},
    wake_catalog::{Catalog, Runtime},
};

const PAPER: Color32 = Color32::WHITE;
const SURFACE: Color32 = Color32::from_rgb(246, 250, 247);
const TEXT: Color32 = Color32::from_rgb(23, 40, 32);
const MUTED: Color32 = Color32::from_rgb(73, 100, 86);
const EDGE: Color32 = Color32::from_rgb(220, 232, 223);
const ACCENT: Color32 = Color32::from_rgb(23, 102, 72);
const ACCENT_HOVER: Color32 = Color32::from_rgb(18, 86, 59);
const ACTIVE: Color32 = Color32::from_rgb(220, 239, 226);
const ERROR: Color32 = Color32::from_rgb(155, 53, 42);
const ACTION_HEIGHT: f32 = 40.0;

#[derive(Default)]
pub(crate) struct InstallerWindow {
    logo: Option<egui::TextureHandle>,
    stations: Vec<Station>,
    selected: Option<IpAddr>,
    search: Option<StationSearch>,
    search_error: Option<String>,
    usb: station::usb::Scan,
    usb_worker: Option<Receiver<Result<station::usb::Scan, String>>>,
    next_usb_scan: Option<Instant>,
    usb_error: Option<String>,
    manual: bool,
    manual_address: String,
    focus_address: bool,
    advanced_open: bool,
    local_build: Option<PathBuf>,
    adb: Option<PathBuf>,
    model: Model,
    catalog: Option<Catalog>,
    catalog_worker: Option<Receiver<Result<Catalog, String>>>,
    catalog_error: Option<String>,
    worker: Option<Receiver<Event>>,
    check_worker: Option<Receiver<Result<CheckedStation, InstallFailure>>>,
    checked: Option<CheckedStation>,
    wifi: wifi::Editor,
    target: Option<InstallTarget>,
    stage: Option<InstallStage>,
    log: Vec<String>,
    log_open: bool,
    attempt: u64,
    failure: Option<InstallFailure>,
    panel_notice: Option<&'static str>,
    installed: Option<Installed>,
}

#[derive(Clone)]
struct InstallTarget {
    name: String,
    address: Address,
}

enum Event {
    Log(String),
    Stage(InstallStage),
    Done(Result<Installed, InstallFailure>),
}

struct InstallFailure {
    details: String,
    issue: Option<InstallIssue>,
}

impl From<goodwin_error::Error> for InstallFailure {
    fn from(error: goodwin_error::Error) -> Self {
        Self {
            issue: station::install_issue(&error),
            details: format!("{error:#}"),
        }
    }
}

#[derive(Clone, Copy)]
enum RecoveryAction {
    Adb,
    Package,
    Model,
    Recheck,
}

impl RecoveryAction {
    fn label(self) -> &'static str {
        match self {
            Self::Adb => "Открыть настройки ADB",
            Self::Package => "Выбрать другую сборку",
            Self::Model => "Выбрать другую модель",
            Self::Recheck => "Проверить подключение",
        }
    }
}

fn failure_recovery(
    failure: &InstallFailure,
    stage: InstallStage,
) -> (&'static str, Option<RecoveryAction>, bool) {
    use InstallIssue as Issue;
    let (hint, action, retry) = match failure.issue {
        Some(Issue::Adb) => (
            "Укажите исполняемый файл ADB из Android SDK Platform-Tools и снова проверьте подключение.",
            Some(RecoveryAction::Adb),
            false,
        ),
        Some(Issue::Connection) => (
            "Проверьте адрес и порт Станции. При подключении по USB сверьте серийный номер в adb devices.",
            None,
            true,
        ),
        Some(Issue::Root) => (
            "Проверьте права ADB на подготовленной Станции и повторите проверку подключения.",
            None,
            true,
        ),
        Some(Issue::Unsupported) => ("Проверьте модель и подготовку Станции.", None, false),
        Some(Issue::LocalPackage) => (
            "Выберите другой архив или папку со сборкой Goodwin. Можно сбросить выбор, чтобы скачать релиз.",
            Some(RecoveryAction::Package),
            false,
        ),
        Some(Issue::Release) => (
            "Проверьте доступ компьютера к GitHub или выберите локальную сборку.",
            Some(RecoveryAction::Package),
            true,
        ),
        Some(Issue::Model) => (
            "Выберите модель, которую поддерживает выбранная сборка Goodwin.",
            Some(RecoveryAction::Model),
            false,
        ),
        Some(Issue::Locked) => (
            "Дождитесь завершения другой установки. Если она закончилась, проверьте её журнал и состояние восстановления.",
            Some(RecoveryAction::Recheck),
            false,
        ),
        Some(Issue::Layout | Issue::RecoveryFailed) => (
            "Скопируйте журнал для диагностики и проверьте состояние предыдущей установки перед повтором.",
            None,
            false,
        ),
        Some(Issue::Unconfirmed) => (
            "Проверьте подключение к той же Станции, чтобы уточнить состояние установки.",
            Some(RecoveryAction::Recheck),
            false,
        ),
        Some(Issue::RolledBack) => (
            "Посмотрите в журнале, почему Goodwin не запустился. При необходимости выберите другую сборку.",
            Some(RecoveryAction::Package),
            true,
        ),
        None => match stage {
            InstallStage::Connect => (
                "Проверьте адрес, порт ADB и доступность Станции, затем повторите проверку.",
                None,
                true,
            ),
            InstallStage::Package => (
                "Проверьте свободное место на компьютере и выбранную сборку.",
                Some(RecoveryAction::Package),
                true,
            ),
            InstallStage::Transfer => (
                "Проверьте связь со Станцией и свободное место на ней, затем повторите установку.",
                None,
                true,
            ),
            InstallStage::Install => (
                "Проверьте в журнале, на какой операции остановилась установка.",
                None,
                true,
            ),
        },
    };
    (hint, action, retry)
}

fn show_failure(ui: &mut egui::Ui, failure: &InstallFailure, hint: &str) {
    ui.label(
        RichText::new(failure.details.lines().next().unwrap_or(&failure.details)).color(ERROR),
    );
    ui.label(hint);
}

enum SearchEvent {
    Stations(Vec<Station>),
    Done(goodwin_error::Result<()>),
}

struct StationSearch {
    events: Receiver<SearchEvent>,
    found: Vec<Station>,
}

pub(crate) fn configure(ctx: &egui::Context) {
    let mut style = egui::Style {
        visuals: egui::Visuals::light(),
        ..Default::default()
    };
    style.visuals.panel_fill = SURFACE;
    style.visuals.override_text_color = Some(TEXT);
    style.visuals.extreme_bg_color = PAPER;
    style.visuals.text_edit_bg_color = Some(SURFACE);
    style.visuals.selection.bg_fill = ACTIVE;
    style.visuals.selection.stroke.color = ACCENT;
    style.visuals.hyperlink_color = ACCENT;
    style.visuals.widgets.noninteractive.bg_stroke.color = EDGE;
    style.visuals.widgets.inactive.weak_bg_fill = SURFACE;
    style.visuals.widgets.hovered.weak_bg_fill = ACTIVE;
    style.visuals.widgets.active.weak_bg_fill = ACTIVE;
    style.spacing.item_spacing = egui::vec2(9.0, 9.0);
    style.spacing.button_padding = egui::vec2(13.0, 7.0);
    style.spacing.interact_size.y = 33.0;
    for (size, key) in [
        (15.0, egui::TextStyle::Body),
        (15.0, egui::TextStyle::Button),
        (13.0, egui::TextStyle::Small),
        (13.0, egui::TextStyle::Monospace),
    ] {
        style
            .text_styles
            .get_mut(&key)
            .expect("egui default text style")
            .size = size;
    }
    ctx.set_global_style(style);
}

impl eframe::App for InstallerWindow {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll();
        self.poll_check();
        self.wifi.poll();
        if self.check_worker.is_none()
            && self.stage.is_none()
            && let Some(target) = &self.target
        {
            self.wifi.probe(ctx, self.adb.as_deref(), &target.address);
        }
        self.poll_search();
        self.poll_catalog();
        let busy = self.worker.is_some() || self.wifi.saving();
        if busy && ctx.input(|input| input.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.render(ui, self.worker.is_some());
    }
}

fn header(ui: &mut egui::Ui, logo: &mut Option<egui::TextureHandle>) {
    let texture = logo.get_or_insert_with(|| {
        let icon = crate::goodwin_icon();
        let image = egui::ColorImage::from_rgba_unmultiplied(
            [icon.width as usize, icon.height as usize],
            &icon.rgba,
        );
        ui.ctx()
            .load_texture("goodwin-logo", image, egui::TextureOptions::LINEAR)
    });
    ui.horizontal(|ui| {
        ui.image((texture.id(), egui::vec2(43.0, 43.0)));
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(RichText::new("Установщик Goodwin").size(26.0).strong());
            ui.label(RichText::new("Лайт, Лайт 2, Мини, Мини 2, Мини 3 и Мини 3 Про").color(MUTED));
        });
    });
}

fn action_row<R>(ui: &mut egui::Ui, buttons: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
        ui.spacing_mut().button_padding.x = 10.0;
        buttons(ui)
    })
    .inner
}

fn action_bar<R>(ui: &mut egui::Ui, buttons: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.separator();
    action_row(ui, buttons)
}

fn action_button(label: impl Into<egui::WidgetText>) -> egui::Button<'static> {
    egui::Button::new(label)
        .min_size(egui::vec2(0.0, ACTION_HEIGHT))
        .corner_radius(8)
        .wrap_mode(egui::TextWrapMode::Extend)
}

fn primary_action(ui: &mut egui::Ui, label: &str, enabled: bool) -> egui::Response {
    ui.scope(|ui| {
        let widgets = &mut ui.visuals_mut().widgets;
        widgets.noninteractive.weak_bg_fill = SURFACE;
        widgets.inactive.weak_bg_fill = if enabled { ACCENT } else { SURFACE };
        widgets.hovered.weak_bg_fill = ACCENT_HOVER;
        widgets.active.weak_bg_fill = ACCENT_HOVER;
        ui.add_enabled(
            enabled,
            action_button(
                RichText::new(label)
                    .strong()
                    .color(if enabled { PAPER } else { MUTED }),
            ),
        )
    })
    .inner
}

fn target_summary(ui: &mut egui::Ui, target: &InstallTarget) {
    egui::Frame::new()
        .fill(SURFACE)
        .inner_margin(9)
        .corner_radius(8)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(&target.name).strong());
                ui.label(
                    RichText::new(target.address.serial())
                        .monospace()
                        .color(MUTED),
                );
            });
        });
}

fn panel_address(ui: &mut egui::Ui, installed: &Installed, usb: bool) {
    let usb_only = usb && installed.usb_lan_panel.is_none();
    egui::Frame::new()
        .fill(SURFACE)
        .inner_margin(10)
        .corner_radius(8)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.small(if usb_only {
                "Адрес панели через USB"
            } else {
                "Адрес панели в локальной сети"
            });
            ui.label(RichText::new(installed.display_panel()).monospace());
            if usb_only {
                ui.small("Доступен на этом компьютере, пока Станция подключена по USB.");
            }
        });
}

const INSTALL_STEPS: [(InstallStage, &str); 4] = [
    (InstallStage::Connect, "Подключение"),
    (InstallStage::Package, "Подготовка пакета"),
    (InstallStage::Transfer, "Передача на Станцию"),
    (InstallStage::Install, "Установка и проверка запуска"),
];

fn card(ui: &mut egui::Ui, body: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(PAPER)
        .stroke(egui::Stroke::new(1.0_f32, EDGE))
        .corner_radius(12)
        .inner_margin(15)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            body(ui);
        });
}

fn secondary_action(ui: &mut egui::Ui, label: &str, selected: bool) -> egui::Response {
    ui.scope(|ui| {
        let widgets = &mut ui.visuals_mut().widgets;
        widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, EDGE);
        widgets.active.bg_stroke = egui::Stroke::new(1.0_f32, ACCENT);
        ui.add(action_button(RichText::new(label).color(ACCENT)).selected(selected))
    })
    .inner
}

fn log_toggle(ui: &mut egui::Ui, open: bool) -> egui::Response {
    let chevron = egui::IdSalt::new("log_chevron");
    let button = egui::Button::new((
        egui::Atom::custom(chevron, egui::Vec2::splat(12.0)),
        "Журнал установки",
    ))
    .frame_when_inactive(false)
    .corner_radius(8)
    .min_size(egui::vec2(0.0, ACTION_HEIGHT))
    .atom_ui(ui);
    if let Some(rect) = button.rect(chevron) {
        let center = rect.center();
        let points = if open {
            [
                egui::vec2(-3.5, -1.5),
                egui::vec2(0.0, 2.0),
                egui::vec2(3.5, -1.5),
            ]
        } else {
            [
                egui::vec2(-1.5, -3.5),
                egui::vec2(2.0, 0.0),
                egui::vec2(-1.5, 3.5),
            ]
        };
        ui.painter().line(
            points.map(|point| center + point).to_vec(),
            egui::Stroke::new(1.5_f32, MUTED),
        );
    }
    button.response
}

fn station_row(ui: &mut egui::Ui, station: &Station, selected: bool) -> egui::Response {
    let marker = egui::IdSalt::new("selection");
    let address = station.address.to_string();
    let response = egui::Button::selectable(
        selected,
        (
            egui::Atom::custom(marker, egui::Vec2::splat(16.0)),
            RichText::new(&station.name).strong(),
        ),
    )
    .right_text(RichText::new(&address).color(MUTED).monospace().small())
    .min_size(egui::vec2(ui.available_width(), 38.0))
    .corner_radius(8)
    .truncate()
    .atom_ui(ui);
    if let Some(rect) = response.rect(marker)
        && ui.is_rect_visible(rect)
    {
        let center = rect.center();
        if selected {
            ui.painter().circle_filled(center, 7.0, ACCENT);
            ui.painter().line(
                vec![
                    center + egui::vec2(-3.4, 0.0),
                    center + egui::vec2(-1.1, 2.3),
                    center + egui::vec2(3.5, -2.3),
                ],
                egui::Stroke::new(1.4_f32, PAPER),
            );
        } else {
            ui.painter()
                .circle_stroke(center, 6.5, egui::Stroke::new(1.0_f32, MUTED));
        }
    }
    response
        .response
        .on_hover_text(format!("{} · {address}", station.name))
}

impl InstallerWindow {
    pub(crate) fn new(ctx: &egui::Context) -> Self {
        let mut window = Self::default();
        window.start_search(ctx);
        window.load_catalog(ctx);
        window
    }

    fn render(&mut self, ui: &mut egui::Ui, busy: bool) {
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(SURFACE).inner_margin(16))
            .show(ui, |ui| {
                header(ui, &mut self.logo);
                ui.add_space(10.0);

                if self.stage.is_some() && busy {
                    self.installation(ui, busy);
                    self.installation_log(ui, true);
                } else {
                    egui::ScrollArea::vertical()
                        .id_salt("setup")
                        .show(ui, |ui| {
                            if self.stage.is_some() {
                                self.installation(ui, false);
                                if self.stage.is_some() {
                                    self.installation_log(ui, false);
                                }
                            } else if self.target.is_some() {
                                self.connection_screen(ui);
                            } else {
                                self.station_fields(ui);
                            }
                        });
                }
            });
        if self.advanced_open {
            self.advanced(ui.ctx());
        }
    }

    fn station_fields(&mut self, ui: &mut egui::Ui) {
        card(ui, |ui| {
            ui.heading("1. Выберите Станцию");
            ui.add_enabled_ui(!self.advanced_open, |ui| {
                self.station_picker(ui);
            });
            let ready = !self.advanced_open
                && if self.manual {
                    !self.manual_address.trim().is_empty()
                } else {
                    self.selected.is_some_and(|address| {
                        self.visible_stations()
                            .iter()
                            .any(|station| station.address == address)
                    })
                };
            let check = ui
                .add_enabled_ui(!self.advanced_open, |ui| {
                    action_bar(ui, |ui| {
                        let check = primary_action(ui, "Проверить связь", ready).clicked();
                        if secondary_action(ui, "Ввести адрес", self.manual).clicked() {
                            self.manual = !self.manual;
                            if self.manual {
                                if self.manual_address.is_empty()
                                    && let Some(ip) = self.selected
                                {
                                    self.manual_address = match ip {
                                        IpAddr::V4(ip) => ip.to_string(),
                                        IpAddr::V6(ip) => format!("[{ip}]"),
                                    };
                                }
                                self.focus_address = true;
                            }
                        }
                        if secondary_action(ui, "Настройки…", false).clicked() {
                            self.advanced_open = true;
                        }
                        check
                    })
                })
                .inner;
            if check {
                self.check_connection(ui.ctx());
            }
        });
    }

    fn wake_model_picker(&mut self, ui: &mut egui::Ui) {
        let keep = if self.checked.is_some_and(|station| station.installed) {
            "Оставить текущую модель"
        } else {
            "«Гудвин» Standard"
        };
        let label = |model: &crate::wake_catalog::Selection| {
            let tier = match model.runtime {
                Runtime::MicroTflite => "Micro INT8",
                Runtime::Micro => "Micro",
                _ => "Standard",
            };
            format!("{} · {tier}", model.wake_word)
        };
        ui.horizontal_wrapped(|ui| {
            ui.label("Модель активации");
            let selected = self.catalog.as_ref().and_then(|catalog| {
                catalog
                    .models
                    .iter()
                    .find(|model| self.model == Model::Id(model.selection.id.clone()))
            });
            egui::ComboBox::from_id_salt("wake_model")
                .selected_text(
                    selected.map_or_else(|| keep.into(), |model| label(&model.selection)),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.model, Model::Keep, keep);
                    if let Some(catalog) = &self.catalog {
                        for model in &catalog.models {
                            ui.selectable_value(
                                &mut self.model,
                                Model::Id(model.selection.id.clone()),
                                label(&model.selection),
                            );
                        }
                    }
                });
            if self.catalog_worker.is_some() {
                ui.spinner();
                ui.label("Загружаем список…");
            } else if let Some(error) = &self.catalog_error {
                ui.label(RichText::new("Список моделей недоступен").color(ERROR))
                    .on_hover_text(error);
                if ui.add(action_button("Повторить")).clicked() {
                    self.load_catalog(ui.ctx());
                }
            }
        });
    }

    fn load_catalog(&mut self, ctx: &egui::Context) {
        let (send, receive) = mpsc::channel();
        self.catalog_worker = Some(receive);
        self.catalog_error = None;
        let ctx = ctx.clone();
        thread::spawn(move || {
            let catalog = Catalog::latest(Runtime::available(true, true))
                .map_err(|error| format!("{error:#}"))
                .and_then(|catalog| {
                    if catalog.models.is_empty() {
                        Err("В релизе нет совместимых моделей".into())
                    } else {
                        Ok(catalog)
                    }
                });
            let _ = send.send(catalog);
            ctx.request_repaint();
        });
    }

    fn poll_catalog(&mut self) {
        let Some(worker) = &self.catalog_worker else {
            return;
        };
        match worker.try_recv() {
            Ok(Ok(catalog)) => self.catalog = Some(catalog),
            Ok(Err(error)) => self.catalog_error = Some(error),
            Err(TryRecvError::Disconnected) => {
                self.catalog_error = Some("Не удалось получить список моделей".into())
            }
            Err(TryRecvError::Empty) => return,
        }
        self.catalog_worker = None;
    }

    fn usb_picker(&mut self, ui: &mut egui::Ui) {
        let interval = Duration::from_secs(3);
        if let Some(worker) = &self.usb_worker {
            match worker.try_recv() {
                Ok(Ok(scan)) => {
                    self.usb = scan;
                    self.usb_error = None;
                }
                Ok(Err(message)) => {
                    self.usb = Default::default();
                    self.usb_error = Some(message);
                }
                Err(TryRecvError::Disconnected) => self.usb = Default::default(),
                Err(TryRecvError::Empty) => return self.usb_rows(ui),
            }
            self.usb_worker = None;
            self.next_usb_scan = Some(Instant::now() + interval);
        }
        if self.next_usb_scan.is_none_or(|next| Instant::now() >= next) {
            let (send, receive) = mpsc::channel();
            self.usb_worker = Some(receive);
            let ctx = ui.ctx().clone();
            let adb = self.adb.clone().unwrap_or_else(station::default_adb);
            thread::spawn(move || {
                let result = station::usb::scan(&adb).map_err(|error| error.to_string());
                let _ = send.send(result);
                ctx.request_repaint();
            });
        }
        ui.ctx().request_repaint_after(interval);
        self.usb_rows(ui);
    }

    fn usb_rows(&mut self, ui: &mut egui::Ui) {
        if self.usb.boot {
            ui.label(station::usb::BOOT_HINT);
        }
        if self.usb.waiting_for_adb {
            ui.label("USB-устройство обнаружено. Ожидаем подключения ADB.");
        }
        if let Some(message) = &self.usb_error {
            ui.label(RichText::new(message).color(ERROR));
        }
        for serial in &self.usb.stations {
            if ui
                .add(action_button(format!("Станция · USB · {serial}")).truncate())
                .clicked()
            {
                self.target = Some(InstallTarget {
                    name: "Станция · USB".into(),
                    address: Address::Usb(serial.clone()),
                });
                self.run_check(ui.ctx());
                break;
            }
        }
    }

    fn station_picker(&mut self, ui: &mut egui::Ui) {
        self.usb_picker(ui);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Станции в локальной сети")
                    .size(17.0)
                    .strong(),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let slot = egui::vec2(100.0, ACTION_HEIGHT);
                if self.search.is_some() {
                    ui.allocate_ui_with_layout(
                        slot,
                        egui::Layout::left_to_right(egui::Align::Center)
                            .with_main_align(egui::Align::Center),
                        |ui| {
                            ui.add(egui::Spinner::new().size(13.0).color(MUTED));
                            ui.label(RichText::new("Поиск…").color(MUTED).small());
                        },
                    );
                } else if ui.add_sized(slot, action_button("Обновить")).clicked() {
                    self.start_search(ui.ctx());
                }
            });
        });

        let stations = self.visible_stations();
        if stations.is_empty() {
            ui.allocate_ui(egui::vec2(ui.available_width(), 38.0), |ui| {
                if let Some(error) = &self.search_error {
                    ui.label(RichText::new(error).color(ERROR).small());
                } else if self.search.is_none() {
                    ui.label(RichText::new("В локальной сети Станции не найдены.").color(MUTED));
                    ui.label(
                        RichText::new(
                            "Проверьте, что компьютер и Станция подключены к одной сети.",
                        )
                        .color(MUTED)
                        .small(),
                    );
                }
            });
        } else {
            let choice = egui::ScrollArea::vertical()
                .id_salt("stations")
                .max_height(208.0)
                .show(ui, |ui| {
                    let mut choice = None;
                    for station in stations {
                        let selected = !self.manual && self.selected == Some(station.address);
                        let response = ui
                            .push_id(station.address, |ui| station_row(ui, station, selected))
                            .inner;
                        if response.clicked() {
                            choice = Some(station.address);
                        }
                    }
                    choice
                })
                .inner;
            if let Some(address) = choice {
                self.selected = Some(address);
                self.manual = false;
            }
        }

        if self.manual {
            let label = ui.label("IP-адрес, имя Станции или USB-серийный номер");
            let input = ui
                .add(
                    egui::TextEdit::singleline(&mut self.manual_address)
                        .desired_width(f32::INFINITY)
                        .hint_text("Например, 192.168.1.42")
                        .margin(egui::vec2(10.0, 8.0)),
                )
                .labelled_by(label.id);
            ui.label(
                RichText::new("Для USB введите usb: и серийный номер из adb devices. Сетевой порт по умолчанию — 5555.")
                    .small()
                    .color(MUTED),
            );
            if let Some(error) = &self.failure {
                ui.label(RichText::new(&error.details).color(ERROR));
            }
            if input.changed() {
                self.failure = None;
            }
            if std::mem::take(&mut self.focus_address) {
                input.request_focus();
            }
        }
    }

    fn visible_stations(&self) -> &[Station] {
        if self.stations.is_empty()
            && let Some(search) = &self.search
        {
            &search.found
        } else {
            &self.stations
        }
    }

    fn advanced(&mut self, ctx: &egui::Context) {
        let modal = egui::Modal::new(egui::Id::unique("advanced"))
            .frame(
                egui::Frame::popup(&ctx.global_style())
                    .fill(PAPER)
                    .corner_radius(12)
                    .inner_margin(20),
            )
            .backdrop_color(Color32::from_black_alpha(64))
            .show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 64.0).clamp(0.0, 390.0));
                ui.label(
                    RichText::new("Дополнительные настройки")
                        .size(20.0)
                        .strong(),
                );
                ui.add_space(4.0);
                ui.label(RichText::new("ADB").strong());
                let label = self.adb.as_deref().map_or_else(
                    || "Рядом с приложением или в PATH".into(),
                    |path| path.display().to_string(),
                );
                ui.add(egui::Label::new(RichText::new(&label).color(MUTED).small()).truncate())
                    .on_hover_text(label);
                action_row(ui, |ui| {
                    if ui.add(action_button("Выбрать ADB…")).clicked()
                        && let Some(path) = rfd::FileDialog::new()
                            .set_title("Выберите исполняемый файл ADB")
                            .pick_file()
                    {
                        self.adb = Some(path);
                    }
                    if self.adb.is_some() && ui.add(action_button("Сбросить")).clicked() {
                        self.adb = None;
                    }
                });
                ui.separator();
                ui.label(RichText::new("Локальная сборка").strong());
                if let Some(path) = &self.local_build {
                    let label = path.display().to_string();
                    ui.add(egui::Label::new(RichText::new(&label).color(MUTED).small()).truncate())
                        .on_hover_text(label);
                } else {
                    ui.label(
                        RichText::new("Для тестов подойдёт архив .tar.gz или папка со сборкой.")
                            .color(MUTED)
                            .small(),
                    );
                }
                action_row(ui, |ui| {
                    if ui.add(action_button("Архив…")).clicked()
                        && let Some(path) = self
                            .local_dialog()
                            .set_title("Выберите архив Goodwin")
                            .add_filter("Архив Goodwin", &["gz"])
                            .pick_file()
                    {
                        self.local_build = Some(path);
                    }
                    if ui.add(action_button("Папка…")).clicked()
                        && let Some(path) = self
                            .local_dialog()
                            .set_title("Выберите папку со сборкой Goodwin")
                            .pick_folder()
                    {
                        self.local_build = Some(path);
                    }
                    if self.local_build.is_some() && ui.add(action_button("Сбросить")).clicked()
                    {
                        self.local_build = None;
                    }
                });
                ui.separator();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    primary_action(ui, "Готово", true).clicked()
                })
                .inner
            });
        if modal.inner || modal.should_close() {
            self.advanced_open = false;
        }
    }

    fn local_dialog(&self) -> rfd::FileDialog {
        let dialog = rfd::FileDialog::new();
        match self.local_build.as_deref() {
            Some(path) if path.is_dir() => dialog.set_directory(path),
            Some(path) if path.is_file() => {
                dialog.set_directory(path.parent().unwrap_or(Path::new(".")))
            }
            _ => dialog,
        }
    }

    fn connection_screen(&mut self, ui: &mut egui::Ui) {
        let Some(target) = self.target.clone() else {
            return;
        };
        if self.wifi.open {
            let adb = self.adb.clone().unwrap_or_else(station::default_adb);
            card(ui, |ui| {
                ui.heading("Сети Wi-Fi");
                target_summary(ui, &target);
                self.wifi.show(ui, &adb, &target.address);
            });
            return;
        }
        let mut back = false;
        let mut check = false;
        let mut install = false;
        let mut recovery = None;
        let checking = self.check_worker.is_some();
        let mut recovery_action = None;
        let mut can_retry = false;
        card(ui, |ui| {
            ui.heading("2. Проверьте подключение");
            target_summary(ui, &target);
            if checking {
                ui.horizontal_wrapped(|ui| {
                    ui.spinner();
                    ui.label("Проверяем ADB, права и совместимость Станции…");
                });
            } else if let Some(station) = self.checked {
                ui.label(
                    RichText::new(format!(
                        "{} ({}) готова",
                        station.profile.label, station.profile.board
                    ))
                    .color(ACCENT)
                    .strong(),
                );
                ui.label(if let Some(path) = &self.local_build {
                    format!("Источник: {}", path.display())
                } else {
                    "Источник: последний стабильный релиз Goodwin".into()
                });
                self.wake_model_picker(ui);
            } else if let Some(error) = &self.failure {
                let (hint, action, retry) = failure_recovery(error, InstallStage::Connect);
                show_failure(ui, error, hint);
                ui.collapsing("Подробности", |ui| {
                    ui.label(&error.details);
                    if ui.add(action_button("Скопировать подробности")).clicked()
                    {
                        ui.ctx().copy_text(error.details.clone());
                    }
                });
                recovery_action = action;
                can_retry = retry;
            }
            action_bar(ui, |ui| {
                if let Some(station) = self.checked {
                    let label = if station.installed {
                        "Обновить Goodwin"
                    } else {
                        "Установить Goodwin"
                    };
                    install = primary_action(ui, label, true).clicked();
                }
                if let Some(action) = recovery_action
                    && primary_action(ui, action.label(), true).clicked()
                {
                    recovery = Some(action);
                }
                if can_retry {
                    check = if recovery_action.is_some() {
                        ui.add(action_button("Повторить")).clicked()
                    } else {
                        primary_action(ui, "Повторить проверку", true).clicked()
                    };
                }
                if !checking {
                    self.wifi.entry(ui);
                }
                back = ui.add_enabled(!checking, action_button("Назад")).clicked();
            });
        });
        if back {
            self.reset_target();
        } else if install {
            self.start(ui.ctx());
        } else if let Some(recovery) = recovery {
            self.recover(recovery, ui.ctx());
        } else if check {
            self.run_check(ui.ctx());
        }
    }

    fn installation(&mut self, ui: &mut egui::Ui, busy: bool) {
        let Some(target) = &self.target else { return };
        let mut back = false;
        let mut retry = false;
        let mut recovery = None;
        card(ui, |ui| {
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.spacing_mut().interact_size.y = 21.0;
                let title = if busy {
                    "3. Устанавливаем Goodwin"
                } else if let Some(installed) = &self.installed {
                    if installed.updated {
                        "Goodwin обновлён"
                    } else {
                        "Goodwin установлен"
                    }
                } else {
                    "Установка не завершилась"
                };
                ui.heading(title);
                target_summary(ui, target);
                if busy {
                    let step = self
                        .stage
                        .and_then(|stage| INSTALL_STEPS.iter().position(|(id, _)| *id == stage))
                        .unwrap_or(0);
                    ui.add(
                        egui::ProgressBar::new(step as f32 / INSTALL_STEPS.len() as f32).text(
                            format!(
                                "Этап {} из {} — {}",
                                step + 1,
                                INSTALL_STEPS.len(),
                                INSTALL_STEPS[step].1
                            ),
                        ),
                    );
                    ui.label(
                        RichText::new("Окно можно закрыть после завершения установки.")
                            .small()
                            .color(MUTED),
                    );
                }
            });
            if busy {
                return;
            }

            let (action, can_retry) = if let Some(error) = &self.failure {
                let stage = self.stage.unwrap_or_default();
                let (hint, action, can_retry) = failure_recovery(error, stage);
                show_failure(ui, error, hint);
                (action, can_retry)
            } else {
                (None, false)
            };
            if let Some(installed) = &self.installed {
                ui.label(
                    RichText::new(installed.version.as_ref().map_or_else(
                        || "Сборка не сообщила установленную версию".into(),
                        |version| format!("Установленная версия Goodwin: {version}"),
                    ))
                    .strong(),
                );
                if !installed
                    .version
                    .as_deref()
                    .is_some_and(|version| installed.source.strip_prefix('v') == Some(version))
                {
                    ui.label(RichText::new(&installed.source).color(MUTED).small());
                }
                if !installed.updated {
                    ui.label("В панели вы создадите пароль, подключите провайдера и проверите голосовой ответ.");
                }
                panel_address(ui, installed, matches!(target.address, Address::Usb(_)));
            }
            action_bar(ui, |ui| {
                if let Some(installed) = &self.installed {
                    let open = primary_action(
                        ui,
                        if installed.updated {
                            "Открыть панель"
                        } else {
                            "Настроить Goodwin"
                        },
                        true,
                    );
                    let open = if matches!(target.address, Address::Usb(_)) {
                        open.on_hover_text("Открыть панель через USB")
                    } else {
                        open
                    };
                    if open.clicked() && webbrowser::open(&installed.panel).is_err() {
                        ui.ctx().copy_text(installed.display_panel().to_owned());
                        self.panel_notice =
                            Some("Не удалось открыть браузер. Адрес панели скопирован.");
                    }
                    if ui.add(action_button("Копировать адрес")).clicked() {
                        ui.ctx().copy_text(installed.display_panel().to_owned());
                        self.panel_notice = Some("Адрес панели скопирован.");
                    }
                }
                if let Some(action) = action
                    && primary_action(ui, action.label(), true).clicked()
                {
                    recovery = Some(action);
                }
                if can_retry {
                    retry = if action.is_some() {
                        ui.add(action_button("Повторить")).clicked()
                    } else {
                        primary_action(ui, "Повторить установку", true).clicked()
                    };
                }
                back = ui.add(action_button("Назад")).clicked();
            });
            if let Some(notice) = self.panel_notice {
                ui.label(RichText::new(notice).color(MUTED).small());
            }
        });
        if back {
            self.reset_target();
        } else if let Some(recovery) = recovery {
            self.recover(recovery, ui.ctx());
        } else if retry {
            self.start(ui.ctx());
        }
    }

    fn recover(&mut self, action: RecoveryAction, ctx: &egui::Context) {
        self.stage = None;
        self.failure = None;
        match action {
            RecoveryAction::Adb => {
                self.reset_target();
                self.advanced_open = true;
            }
            RecoveryAction::Package => self.advanced_open = true,
            RecoveryAction::Model => {}
            RecoveryAction::Recheck => self.run_check(ctx),
        }
    }

    fn reset_target(&mut self) {
        self.target = None;
        self.checked = None;
        self.wifi = Default::default();
        self.stage = None;
        self.installed = None;
        self.failure = None;
        self.panel_notice = None;
    }

    fn installation_log(&mut self, ui: &mut egui::Ui, busy: bool) {
        card(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.horizontal(|ui| {
                if log_toggle(ui, self.log_open).clicked() {
                    self.log_open = !self.log_open;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_enabled_ui(!self.log.is_empty(), |ui| {
                        if secondary_action(ui, "Скопировать", false).clicked() {
                            ui.ctx().copy_text(self.log.join("\n"));
                        }
                    });
                });
            });
            if self.log_open {
                ui.separator();
                egui::ScrollArea::vertical()
                    .id_salt(("installation_log", self.attempt))
                    .auto_shrink([false, false])
                    .max_height(if busy { ui.available_height() } else { 160.0 })
                    .min_scrolled_height(0.0)
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        for line in &self.log {
                            ui.add(egui::Label::new(RichText::new(line).monospace()).wrap());
                        }
                    });
            }
        });
    }

    fn check_connection(&mut self, ctx: &egui::Context) {
        let address = if self.manual {
            Address::parse(&self.manual_address)
        } else {
            let Some(ip) = self.selected else { return };
            Ok(Address::from_ip(ip))
        };
        let address = match address {
            Ok(address) => address,
            Err(error) => {
                self.failure = Some(error.into());
                return;
            }
        };
        let name = if self.manual {
            "Станция".into()
        } else {
            self.visible_stations()
                .iter()
                .find(|station| Some(station.address) == self.selected)
                .map_or_else(|| "Станция".into(), |station| station.name.clone())
        };
        self.target = Some(InstallTarget { name, address });
        self.run_check(ctx);
    }

    fn run_check(&mut self, ctx: &egui::Context) {
        let Some(target) = &self.target else {
            return;
        };
        let address = target.address.clone();
        self.wifi = Default::default();
        self.checked = None;
        self.failure = None;
        let adb = self.adb.clone().unwrap_or_else(station::default_adb);
        let (send, receive) = mpsc::channel();
        self.check_worker = Some(receive);
        let ctx = ctx.clone();
        thread::spawn(move || {
            let result = station::check(&adb, &address).map_err(InstallFailure::from);
            let _ = send.send(result);
            ctx.request_repaint();
        });
    }

    fn poll_check(&mut self) {
        let Some(worker) = &self.check_worker else {
            return;
        };
        match worker.try_recv() {
            Ok(Ok(station)) => self.checked = Some(station),
            Ok(Err(error)) => self.failure = Some(error),
            Err(TryRecvError::Disconnected) => {
                self.failure =
                    Some(goodwin_error::report!("Проверка подключения прервалась.").into())
            }
            Err(TryRecvError::Empty) => return,
        }
        self.check_worker = None;
    }

    fn start(&mut self, ctx: &egui::Context) {
        let Some(target) = &self.target else {
            return;
        };
        let address = target.address.clone();
        self.failure = None;
        self.installed = None;
        self.panel_notice = None;
        self.log.clear();
        self.attempt = self.attempt.wrapping_add(1);
        self.stage = Some(InstallStage::Connect);
        let source = self
            .local_build
            .clone()
            .map_or(Source::Latest, Source::Local);
        let adb = self.adb.clone().unwrap_or_else(station::default_adb);
        let model = self.model.clone();
        let catalog = self.catalog.clone();
        let ctx = ctx.clone();
        let (send, receive) = mpsc::channel();
        self.worker = Some(receive);
        thread::spawn(move || {
            let notify = |event| {
                let _ = send.send(event);
                ctx.request_repaint();
            };
            let result = station::install_with_progress(
                &adb,
                address,
                source,
                model,
                catalog
                    .as_ref()
                    .map_or(station::WakeCatalog::Latest, station::WakeCatalog::Loaded),
                |line| notify(Event::Log(line)),
                |stage| notify(Event::Stage(stage)),
            );
            notify(Event::Done(result.map_err(InstallFailure::from)));
        });
    }

    fn start_search(&mut self, ctx: &egui::Context) {
        self.search_error = None;
        let (send, receive) = mpsc::channel();
        self.search = Some(StationSearch {
            events: receive,
            found: Vec::new(),
        });
        let ctx = ctx.clone();
        thread::spawn(move || {
            let result = discovery::search(|stations| {
                let _ = send.send(SearchEvent::Stations(stations));
                ctx.request_repaint();
            });
            let _ = send.send(SearchEvent::Done(result));
            ctx.request_repaint();
        });
    }

    fn poll_search(&mut self) {
        let Some(search) = &mut self.search else {
            return;
        };
        loop {
            match search.events.try_recv() {
                Ok(SearchEvent::Stations(stations)) => search.found = stations,
                Ok(SearchEvent::Done(result)) => {
                    if result.is_ok() {
                        self.stations = std::mem::take(&mut search.found);
                    }
                    self.search = None;
                    self.search_error = result.err().map(|error| format!("{error:#}"));
                    if !self
                        .stations
                        .iter()
                        .any(|station| Some(station.address) == self.selected)
                    {
                        self.selected = match self.stations.as_slice() {
                            [station] => Some(station.address),
                            _ => None,
                        };
                    }
                    break;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.search = None;
                    self.search_error = Some("Поиск прервался.".into());
                    break;
                }
            }
        }
    }

    fn poll(&mut self) {
        let Some(worker) = &self.worker else { return };
        loop {
            match worker.try_recv() {
                Ok(Event::Log(line)) => self.log.push(line),
                Ok(Event::Stage(stage)) => self.stage = Some(stage),
                Ok(Event::Done(result)) => {
                    match result {
                        Ok(installed) => self.installed = Some(installed),
                        Err(error) => self.installation_failed(error),
                    }
                    self.worker = None;
                    break;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.worker = None;
                    self.installation_failed(
                        goodwin_error::Error::from(InstallIssue::Unconfirmed).into(),
                    );
                    break;
                }
            }
        }
    }

    fn installation_failed(&mut self, error: InstallFailure) {
        self.log.extend(error.details.lines().map(str::to_owned));
        self.log_open = true;
        self.failure = Some(error);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn visible_text(
        output: &egui::FullOutput,
        text: &str,
    ) -> Option<(egui::Rect, egui::Rect)> {
        output.shapes.iter().find_map(|shape| {
            let egui::Shape::Text(label) = &shape.shape else {
                return None;
            };
            let bounds = label.visual_bounding_rect();
            (label.galley.text() == text && shape.clip_rect.contains_rect(bounds))
                .then_some((bounds, shape.clip_rect))
        })
    }

    #[test]
    fn installer_requires_verification_or_recovery_before_retrying_uncertain_results() {
        let failure = InstallFailure::from(goodwin_error::Error::from(InstallIssue::Unconfirmed));
        let (_, action, retry) = failure_recovery(&failure, InstallStage::Install);
        assert!(matches!(action, Some(RecoveryAction::Recheck)));
        assert!(!retry);

        let failure =
            InstallFailure::from(goodwin_error::Error::from(InstallIssue::RecoveryFailed));
        let (_, action, retry) = failure_recovery(&failure, InstallStage::Install);
        assert!(action.is_none());
        assert!(!retry);
    }

    #[test]
    fn installation_action_appears_only_after_a_successful_connection_check() {
        let ctx = egui::Context::default();
        configure(&ctx);
        let (send, receive) = mpsc::channel();
        let mut window = InstallerWindow {
            target: Some(InstallTarget {
                name: "Станция Мини 3".into(),
                address: Address::parse("192.168.1.42").unwrap(),
            }),
            check_worker: Some(receive),
            ..Default::default()
        };
        let draw = |window: &mut InstallerWindow| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(460.0, 370.0),
                    )),
                    ..Default::default()
                },
                |ui| window.render(ui, false),
            )
        };
        let target = window.target.take();
        draw(&mut window);
        assert_action_row(
            &draw(&mut window),
            &["Проверить связь", "Ввести адрес", "Настройки…"],
        );
        window.target = target;
        let pending = draw(&mut window);
        assert!(visible_text(&pending, "Установить Goodwin").is_none());
        assert!(visible_text(&pending, "Обновить Goodwin").is_none());

        send.send(Ok(CheckedStation {
            profile: crate::station_profile::StationProfile::from_board("bergamot").unwrap(),
            installed: true,
        }))
        .unwrap();
        window.poll_check();
        draw(&mut window);
        let verified = draw(&mut window);
        assert!(visible_text(&verified, "Станция Мини 3 (bergamot) готова").is_some());
        assert!(visible_text(&verified, "192.168.1.42:5555").is_some());
        assert!(visible_text(&verified, "Обновить Goodwin").is_some());
        assert!(visible_text(&verified, "Установить Goodwin").is_none());
        assert_action_row(&verified, &["Обновить Goodwin", "Сети Wi-Fi…", "Назад"]);
    }

    fn assert_action_row(output: &egui::FullOutput, labels: &[&str]) {
        let mut previous: Option<egui::Rect> = None;
        for label in labels {
            let (bounds, _) = visible_text(output, label).unwrap_or_else(|| {
                let drawn = output
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        egui::Shape::Text(t) => Some((t.galley.text(), t.visual_bounding_rect())),
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                panic!("Missing action {label}: {drawn:?}")
            });
            if let Some(previous) = previous {
                assert!(
                    previous.right() < bounds.left(),
                    "Action {label}: {bounds:?}"
                );
                assert!((previous.center().y - bounds.center().y).abs() < 2.0);
            }
            previous = Some(bounds);
        }
    }

    #[test]
    fn usb_completion_groups_actions_and_copies_the_visible_lan_address() {
        const LAN: &str = "http://192.168.1.42:8787/";
        const USB: &str = "http://127.0.0.1:55765/";
        let ctx = egui::Context::default();
        configure(&ctx);
        let mut window = InstallerWindow {
            target: Some(InstallTarget {
                name: "Станция · USB".into(),
                address: Address::Usb("mini1".into()),
            }),
            stage: Some(InstallStage::Install),
            installed: Some(Installed {
                source: "v0.10.0".into(),
                panel: USB.into(),
                usb_lan_panel: Some(LAN.into()),
                updated: false,
                version: Some("0.10.0".into()),
            }),
            ..Default::default()
        };
        let draw = |window: &mut InstallerWindow, width, events| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 370.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| window.render(ui, false),
            )
        };
        for width in [580.0, 460.0] {
            draw(&mut window, width, vec![]);
            let frame = draw(&mut window, width, vec![]);
            assert!(visible_text(&frame, LAN).is_some());
            assert!(visible_text(&frame, USB).is_none());
            assert_action_row(&frame, &["Настроить Goodwin", "Копировать адрес", "Назад"]);
            let pos = visible_text(&frame, "Копировать адрес").unwrap().0.center();
            let pointer = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            draw(
                &mut window,
                width,
                vec![egui::Event::PointerMoved(pos), pointer(true)],
            );
            let copied = draw(&mut window, width, vec![pointer(false)]);
            assert!(
                copied
                    .platform_output
                    .commands
                    .contains(&egui::OutputCommand::CopyText(LAN.into()))
            );
        }
        window.installed.as_mut().unwrap().usb_lan_panel = None;
        let fallback = draw(&mut window, 460.0, vec![]);
        assert!(visible_text(&fallback, USB).is_some());
        assert!(visible_text(&fallback, "Адрес панели через USB").is_some());
        assert!(visible_text(&fallback, LAN).is_none());
    }

    #[test]
    fn scrolling_the_installation_log_keeps_the_header_and_stage_in_place() {
        let ctx = egui::Context::default();
        configure(&ctx);
        let bounds = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(460.0, 370.0));
        let mut window = InstallerWindow {
            target: Some(InstallTarget {
                name: "Станция Мини 3".into(),
                address: Address::parse("192.168.1.42:5555").unwrap(),
            }),
            stage: Some(InstallStage::Transfer),
            log_open: true,
            log: (0..60).map(|line| format!("Log entry {line:02}")).collect(),
            ..Default::default()
        };
        let frame = |window: &mut InstallerWindow, events| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(bounds),
                    events,
                    ..Default::default()
                },
                |ui| window.render(ui, true),
            )
        };
        frame(&mut window, vec![]);
        let at_end = frame(&mut window, vec![]);
        let header = visible_text(&at_end, "Установщик Goodwin").unwrap().0;
        let stage = visible_text(&at_end, "Этап 3 из 4 — Передача на Станцию")
            .unwrap()
            .0;
        let (_, log_clip) = visible_text(&at_end, "Log entry 59").unwrap_or_else(|| {
            let labels: Vec<_> = at_end
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(label) => Some((
                        label.galley.text(),
                        label.visual_bounding_rect(),
                        shape.clip_rect,
                    )),
                    _ => None,
                })
                .collect();
            panic!("Log tail is outside the view: {labels:?}");
        });
        assert!(visible_text(&at_end, "192.168.1.42:5555").is_some());
        assert!(visible_text(&at_end, "Установить или обновить").is_none());
        assert!(log_clip.width() > bounds.width() * 0.75);
        assert!(bounds.contains_rect(log_clip));

        window.log.push("Log entry 60".into());
        frame(&mut window, vec![]);
        let following = frame(&mut window, vec![]);
        assert!(visible_text(&following, "Log entry 60").is_some());

        frame(
            &mut window,
            vec![
                egui::Event::PointerMoved(log_clip.center()),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, 240.0),
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Wheel,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        let earlier = frame(&mut window, vec![]);
        assert!(visible_text(&earlier, "Log entry 60").is_none());
        assert_eq!(
            visible_text(&earlier, "Установщик Goodwin").unwrap().0,
            header
        );
        assert_eq!(
            visible_text(&earlier, "Этап 3 из 4 — Передача на Станцию")
                .unwrap()
                .0,
            stage
        );

        window.log.push("Log entry 61".into());
        frame(&mut window, vec![]);
        let new_entry = frame(&mut window, vec![]);
        assert!(visible_text(&new_entry, "Log entry 61").is_none());
    }
}
