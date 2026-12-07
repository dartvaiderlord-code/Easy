mod net;
use eframe::egui::{self, Color32, RichText};
use net::{Event, Network, Peer};
use std::{collections::{HashMap, VecDeque}, path::PathBuf, sync::mpsc::{self, Receiver, SyncSender}, time::{Duration, Instant}};

struct Chat { peer: Peer, seen: Instant, messages: Vec<(String, bool)> }
struct Offer { peer: Peer, name: String, len: u64, reply: SyncSender<bool> }
struct Easy {
    net: Option<Network>, rx: Receiver<Event>, chats: HashMap<String, Chat>,
    selected: Option<String>, draft: String, limit: u32, unlimited: bool, dark: bool, settings: bool,
    offers: VecDeque<Offer>, progress: HashMap<String, (u64, u64, f64)>,
    status: String, path: String, data: PathBuf,
    #[cfg(target_os = "android")]
    android_app: Option<winit::platform::android::activity::AndroidApp>,
}
impl Easy {
    fn new(cc: &eframe::CreationContext<'_>, data: PathBuf) -> Self {
        let _ = std::fs::create_dir_all(&data);
        let who = net::identity(&data);
        let (tx, rx) = mpsc::sync_channel(256);
        let (net, status) = match Network::start(who, data.join("received"), tx) {
            Ok(n) => (Some(n), String::new()), Err(e) => (None, format!("Network: {e}")),
        };
        let mut style = (*cc.egui_ctx.style()).clone();
        style.spacing.item_spacing = egui::vec2(8.0, 9.0);
        style.spacing.button_padding = egui::vec2(13.0, 9.0);
        cc.egui_ctx.set_style(style);
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        Self { net, rx, chats: HashMap::new(), selected: None, draft: String::new(), limit: 100, unlimited: true,
            dark: true, settings: false, offers: VecDeque::new(), progress: HashMap::new(),
            status, path: String::new(), data,
            #[cfg(target_os = "android")]
            android_app: None,
        }
    }
    fn chat(&mut self, peer: Peer) -> &mut Chat {
        let c = self.chats.entry(peer.who.id.clone()).or_insert_with(|| Chat { peer: peer.clone(), seen: Instant::now(), messages: Vec::new() });
        c.peer = peer; c.seen = Instant::now(); c
    }
    fn poll(&mut self) {
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Event::Seen(p) => { self.chat(p); }
                Event::Message(p, text, mine) => {
                    let id = p.who.id.clone();
                    self.chat(p).messages.push((text, mine));
                    if self.selected.is_none() { self.selected = Some(id); }
                }
                Event::Offer { peer, name, len, reply } => self.offers.push_back(Offer { peer, name, len, reply }),
                Event::Progress { peer, done, total, mbps } => { self.progress.insert(peer, (done, total, mbps)); }
                Event::Error(s) => self.status = s,
            }
        }
    }
    fn list(&mut self, ui: &mut egui::Ui) {
        ui.heading("Устройства");
        ui.label(RichText::new("В вашей локальной сети").weak().small());
        ui.separator();
        let mut keys: Vec<_> = self.chats.keys().cloned().collect();
        keys.sort_by_key(|k| self.chats[k].peer.who.name.clone());
        egui::ScrollArea::vertical().show(ui, |ui| {
            if keys.is_empty() { ui.label("Поиск устройств…"); }
            for k in keys {
                let c = &self.chats[&k];
                let online = c.seen.elapsed() < Duration::from_secs(12);
                let label = format!("{}  {}\n     {}", if online { "●" } else { "○" }, c.peer.who.name, if online { "В сети" } else { "Не в сети" });
                if ui.selectable_label(self.selected.as_ref() == Some(&k), label).clicked() { self.selected = Some(k); }
            }
        });
    }
    fn send_file(&self, id: &str, path: PathBuf) {
        if let (Some(n), Some(c)) = (&self.net, self.chats.get(id)) {
            n.send(c.peer.clone(), None, Some(path), if self.unlimited { 0 } else { self.limit });
        }
    }
    fn conversation(&mut self, ui: &mut egui::Ui, narrow: bool) {
        let Some(id) = self.selected.clone() else { ui.centered_and_justified(|ui| { ui.label("Выберите устройство, чтобы начать общение"); }); return; };
        ui.horizontal(|ui| {
            if narrow && ui.button("‹").clicked() { self.selected = None; }
            if let Some(c) = self.chats.get(&id) { ui.heading(&c.peer.who.name); }
        });
        ui.separator();
        if self.selected.is_none() { return; }
        let room = (ui.available_height() - 115.0).max(70.0);
        egui::ScrollArea::vertical().id_salt(&id).max_height(room).stick_to_bottom(true).show(ui, |ui| {
            if let Some(c) = self.chats.get(&id) {
                if c.messages.is_empty() { ui.label(RichText::new("Начните диалог").weak()); }
                for (text, mine) in &c.messages {
                    let layout = if *mine { egui::Layout::right_to_left(egui::Align::Min) } else { egui::Layout::left_to_right(egui::Align::Min) };
                    ui.with_layout(layout, |ui| {
                        let fill = if *mine { if self.dark { Color32::from_rgb(35, 83, 133) } else { Color32::from_rgb(202, 229, 255) } } else { ui.visuals().widgets.inactive.bg_fill };
                        egui::Frame::new().fill(fill).corner_radius(12).inner_margin(12).show(ui, |ui| {
                            ui.set_max_width((ui.available_width() * 0.78).max(100.0));
                            ui.add(egui::Label::new(text).wrap());
                        });
                    });
                    ui.add_space(5.0);
                }
            }
        });
        if let Some((done, total, mbps)) = self.progress.get(&id) {
            ui.add(egui::ProgressBar::new(if *total == 0 { 1.0 } else { *done as f32 / *total as f32 }).text(format!("{:.1} Мбит/с", mbps)));
        }
        ui.horizontal(|ui| {
            if ui.button("+").clicked() {
                #[cfg(not(target_os = "android"))]
                if let Some(path) = rfd::FileDialog::new().pick_file() { self.send_file(&id, path); }
                #[cfg(target_os = "android")]
                { self.status = "Введите доступный приложению путь к файлу ниже".into(); }
            }
            let width = (ui.available_width() - 95.0).max(65.0);
            let input = ui.add_sized([width, 40.0], egui::TextEdit::singleline(&mut self.draft).hint_text("Сообщение"));
            let enter = input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (ui.button("Отправить").clicked() || enter) && !self.draft.trim().is_empty() {
                if let (Some(n), Some(c)) = (&self.net, self.chats.get(&id)) {
                    n.send(c.peer.clone(), Some(std::mem::take(&mut self.draft)), None, if self.unlimited { 0 } else { self.limit });
                }
            }
        });
        #[cfg(target_os = "android")]
        ui.horizontal(|ui| {
            ui.text_edit_singleline(&mut self.path);
            if ui.button("Файл").clicked() && !self.path.is_empty() { self.send_file(&id, PathBuf::from(&self.path)); }
        });
    }
}
impl eframe::App for Easy {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.poll();
        ctx.request_repaint_after(Duration::from_millis(250));
        let mut safe = ctx.screen_rect();
        #[cfg(target_os = "android")]
        {
            // NativeActivity surfaces may include the status and navigation bars.
            // Respect the reported content rect, retaining a conservative fallback
            // when an OEM reports an empty or full-surface rectangle.
            let scale = ctx.pixels_per_point().max(0.1);
            let mut top = 36.0_f32;
            let mut bottom = 32.0_f32;
            let mut left = 0.0_f32;
            let mut right = 0.0_f32;
            if let Some(app) = &self.android_app {
                let r = app.content_rect();
                let w = safe.width() * scale;
                let h = safe.height() * scale;
                if r.right > r.left && r.bottom > r.top &&
                    r.left >= 0 && r.top >= 0 &&
                    r.right as f32 <= w + 2.0 && r.bottom as f32 <= h + 2.0 {
                    top = top.max(r.top as f32 / scale);
                    bottom = bottom.max((h - r.bottom as f32).max(0.0) / scale);
                    left = r.left as f32 / scale;
                    right = (w - r.right as f32).max(0.0) / scale;
                }
            }
            // Avoid consuming the whole viewport when the IME is visible.
            top = top.min(safe.height() * 0.2);
            bottom = bottom.min((safe.height() - top - 120.0).max(0.0));
            left = left.min(safe.width() * 0.2);
            right = right.min(safe.width() * 0.2);
            let frame = egui::Frame::new().fill(ctx.style().visuals.panel_fill);
            egui::TopBottomPanel::top("android_status_inset").exact_height(top)
                .frame(frame).show(ctx, |_| {});
            egui::TopBottomPanel::bottom("android_navigation_inset").exact_height(bottom)
                .frame(frame).show(ctx, |_| {});
            if left > 0.0 {
                egui::SidePanel::left("android_left_inset").exact_width(left).resizable(false)
                    .frame(frame).show(ctx, |_| {});
            }
            if right > 0.0 {
                egui::SidePanel::right("android_right_inset").exact_width(right).resizable(false)
                    .frame(frame).show(ctx, |_| {});
            }
            safe.min += egui::vec2(left, top);
            safe.max -= egui::vec2(right, bottom);
        }
        let narrow = safe.width() < 620.0;
        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading(RichText::new("Easy").color(Color32::from_rgb(65, 155, 238)).size(25.0));
                if let Some(n) = &self.net { ui.label(RichText::new(&n.who.name).weak().small()); }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Настройки").clicked() { self.settings = !self.settings; }
                });
            });
        });
        if !self.status.is_empty() { egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            ui.horizontal(|ui| { if ui.button("×").clicked() { self.status.clear(); } ui.label(&self.status); });
        }); }
        if !narrow {
            egui::SidePanel::left("devices").default_width(260.0).min_width(180.0).show(ctx, |ui| self.list(ui));
        }
        egui::CentralPanel::default().show(ctx, |ui| {
            if narrow && self.selected.is_none() { self.list(ui); } else { self.conversation(ui, narrow); }
        });
        if self.settings {
            let mut open = true;
            egui::Window::new("Настройки").constrain_to(safe).open(&mut open).collapsible(false).show(ctx, |ui| {
                if ui.checkbox(&mut self.dark, "Тёмная тема").changed() { ctx.set_visuals(if self.dark { egui::Visuals::dark() } else { egui::Visuals::light() }); }
                ui.label("Скорость исходящей передачи (на файл)");
                ui.selectable_value(&mut self.unlimited, true, "∞  Без ограничений");
                ui.selectable_value(&mut self.unlimited, false, "Ограничить скорость");
                if self.unlimited {
                    ui.label(RichText::new("Максимум возможностей вашей сети").weak());
                } else {
                    ui.add(egui::Slider::new(&mut self.limit, 1..=10000).logarithmic(true).suffix(" Мбит/с"));
                }
                ui.label(RichText::new("Применяется к новым передачам").weak().small());
                ui.label(format!("Файлы: {}", self.data.join("received").display()));
                ui.label("Предварительная версия: трафик не зашифрован.");
            });
            self.settings = open;
        }
        if let Some(o) = self.offers.front() {
            let mut decision = None;
            egui::Window::new("Входящий файл").constrain_to(safe).collapsible(false).show(ctx, |ui| {
                ui.label(format!("{}: {}", o.peer.who.name, o.name));
                ui.label(format!("{:.2} МБ", o.len as f64 / 1e6));
                ui.horizontal(|ui| { if ui.button("Принять").clicked() { decision = Some(true); } if ui.button("Отклонить").clicked() { decision = Some(false); } });
            });
            if let Some(d) = decision { if let Some(o) = self.offers.pop_front() { let _ = o.reply.try_send(d); } }
        }
    }
}
#[cfg(not(target_os = "android"))]
pub fn desktop() -> eframe::Result<()> {
    let base = std::env::var_os("LOCALAPPDATA").or_else(|| std::env::var_os("HOME")).map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Easy");
    eframe::run_native("Easy", eframe::NativeOptions { viewport: egui::ViewportBuilder::default().with_inner_size([960.0, 650.0]).with_min_inner_size([350.0, 450.0]), ..Default::default() }, Box::new(move |cc| Ok(Box::new(Easy::new(cc, base)))))
}
#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(app: winit::platform::android::activity::AndroidApp) {
    let base = app.internal_data_path().expect("Android internal data directory");
    let options = eframe::NativeOptions { android_app: Some(app.clone()), ..Default::default() };
    let _ = eframe::run_native("Easy", options, Box::new(move |cc| {
        let mut easy = Easy::new(cc, base);
        easy.android_app = Some(app);
        Ok(Box::new(easy))
    }));
}
