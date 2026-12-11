mod net;
mod storage;
mod groups;
mod transfer;
mod zero_copy;
mod media;
mod chat_ui;
mod brand;
#[cfg(target_os="android")]
mod native_input;
#[cfg(target_os = "windows")]
mod windows_media;
use media::Kind;
#[cfg(target_os = "windows")]
mod windows_tray;
#[cfg(target_os = "android")]
mod android_files;
use storage::{Settings, Content, Message, SavedChat};
use eframe::egui::{self, Color32, RichText};
use net::{Event, Network, Peer};
use std::{collections::{HashMap, VecDeque}, path::PathBuf, sync::mpsc::{self, Receiver, SyncSender}, time::{Duration, Instant}};

macro_rules! field {
    ($self:ident,$ui:ident,$value:ident,$hint:expr,$width:expr,$height:expr,$target:expr) => {{
        let size=[$width,$height];
        #[cfg(target_os="android")]
        { native_input::field($ui,&$self.$value,$hint,size,$self.android_app.as_ref(),&mut $self.text_pending,$target) }
        #[cfg(not(target_os="android"))]
        { $ui.add_sized(size,egui::TextEdit::singleline(&mut $self.$value).hint_text($hint)) }
    }};
}
struct Chat { peer: Peer, seen: Option<Instant>, messages: Vec<Message> }
struct Offer { peer: Peer, name: String, len: u64, reply: SyncSender<bool> }
#[derive(Clone)]
enum LocalAction { Chat(String), Message(String,usize), File(PathBuf), Batch(Vec<(String,usize,String)>,Vec<PathBuf>) }
fn message_stamp(m:&Message)->String{
    m.id.clone().unwrap_or_else(||{
        use std::hash::{Hash,Hasher};
        let mut h=std::collections::hash_map::DefaultHasher::new();
        m.time.hash(&mut h);m.mine.hash(&mut h);m.summary().hash(&mut h);
        if let Content::File{path,..}=&m.content{path.hash(&mut h);}
        format!("{:016x}",h.finish())
    })
}

#[derive(Clone)]
enum ContextTarget { Chat(String), Message(String,usize) }
#[cfg(not(target_os="android"))]
fn device_panel_width(window:f32,requested:f32)->f32{
    requested.clamp(210.0,(window*0.42).min(window-350.0).max(210.0))
}
#[cfg(not(target_os="android"))]
fn bounded_device_panel<R>(ctx:&egui::Context,requested:f32,contents:impl FnOnce(&mut egui::Ui)->R)->egui::InnerResponse<R>{
    let width=device_panel_width(ctx.available_rect().width(),requested);
    egui::SidePanel::left("devices-bounded-v2").exact_width(width).resizable(false).show(ctx,|ui|{
        let rect=ui.available_rect_before_wrap();
        // Independent layout: overflow cannot enlarge the measured panel width.
        let mut child=ui.new_child(egui::UiBuilder::new().id_salt("device-content").max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
        child.set_clip_rect(rect.intersect(ui.clip_rect()));
        child.set_width(rect.width());
        let result=contents(&mut child);
        ui.allocate_rect(rect,egui::Sense::hover());
        result
    })
}
struct Easy {
    #[cfg(not(target_os="android"))]
    device_sidebar_width:f32,
    net: Option<Network>, rx: Receiver<Event>, chats: HashMap<String, Chat>,
    context_target: Option<ContextTarget>, confirm_delete: Option<LocalAction>,
    device_icons:HashMap<String,u8>,
    device_icon_target:Option<String>,
    message_picks:std::collections::BTreeSet<(String,usize,String)>, file_picks:std::collections::BTreeSet<PathBuf>,
    #[cfg(target_os="android")]
    inline_selection:Option<(String,chat_ui::InlineSelection)>,
    selected: Option<String>, draft: String, limit: u32, unlimited: bool, dark: bool, settings: bool, settings_section:u8,
    offers: VecDeque<Offer>, progress: HashMap<String, (u64, u64, f64)>,
    status: String, data: PathBuf, network_retry:Instant,
    search: String, name_edit: String, saved: Settings, downloads:net::DownloadSettings,
    preview: Option<(String, egui::TextureHandle)>,
    auto_accept: bool, tray_enabled: bool, autostart: bool, background: bool, notifications:bool, open_on_click:bool, message_select_mode:bool, file_select_mode:bool,
    chat_search: String, show_files: bool, inbox_check: Instant,
    gallery: bool, gallery_peer:Option<String>, gallery_tiles:bool, gallery_from_home:bool, gallery_search: String, gallery_kind: Option<Kind>, gallery_page: usize,
    thumbs: HashMap<PathBuf, Option<egui::TextureHandle>>,
    inline_cache: chat_ui::InlineCache,
    logo: Option<egui::TextureHandle>, search_open: bool, chat_menu: bool, chat_filter_open: bool,
    #[cfg(target_os="android")]
    composer_geometry: String,
    #[cfg(target_os="android")]
    composer_bottom: i32,
    #[cfg(target_os="android")]
    composer_top: i32,
    #[cfg(target_os="android")]
    composer_surface_height: i32,
    #[cfg(target_os="android")]
    composer_height: f32,
    #[cfg(target_os="android")]
    composer_y: Option<f32>,
    #[cfg(target_os="android")]
    composer_ime: bool,
    #[cfg(target_os="android")]
    composer_reveal: bool,
    #[cfg(target_os="android")]
    repaint_timer: std::sync::mpsc::SyncSender<Instant>,
    #[cfg(target_os="android")]
    composer_open: bool,
    #[cfg(target_os="android")]
    composer_staged: usize,
    #[cfg(target_os="android")]
    composer_rect: Option<egui::Rect>,
    #[cfg(target_os="android")]
    text_pending: Option<native_input::Pending>,
    #[cfg(target_os = "windows")]
    recorder: Option<windows_media::Recorder>,
    #[cfg(target_os = "windows")]
    player: Option<windows_media::Player>,
    inflight: HashMap<String, String>, retry: HashMap<String, Instant>,
    groups: Vec<groups::Group>, group_selected: Option<String>, group_new: bool,
    group_name: String, group_members: std::collections::HashSet<String>, group_draft: String,
    group_inflight: std::collections::HashSet<(String,String,String)>, group_retry: HashMap<(String,String),Instant>,
    speed_testing: bool, speed_result: String,
    file_inflight: std::collections::HashSet<(String,String)>, file_retry: HashMap<(String,String),Instant>,
    file_progress: HashMap<(String,String),(u64,u64,f64)>,
    #[cfg(target_os = "windows")]
    tray: Option<windows_tray::Tray>,
    #[cfg(target_os = "windows")]
    quitting: bool,
    #[cfg(target_os = "android")]
    android_app: Option<android_files::AndroidApp>,
    #[cfg(target_os = "android")]
    pending_file: Option<android_files::Pending>,
    #[cfg(target_os = "android")]
    background_initialized: bool,
}
impl Easy {
    fn new(cc: &eframe::CreationContext<'_>, data: PathBuf) -> Self {
        let mut app=Self::new_context(&cc.egui_ctx,data);
        #[cfg(target_os="windows")]
        {
            use raw_window_handle::{HasWindowHandle,RawWindowHandle};
            if let Ok(handle)=cc.window_handle(){
                if let RawWindowHandle::Win32(win)=handle.as_raw(){
                    app.tray=match windows_tray::Tray::new(&cc.egui_ctx,win.hwnd.get(),&app.data){
                        Ok(tray)=>Some(tray),Err(e)=>{app.status=format!("Системный трей недоступен: {e}");None}
                    };
                }
            }
        }
        app
    }
    fn new_context(ctx:&egui::Context,data:PathBuf)->Self {
        let _ = std::fs::create_dir_all(&data);
        let who = net::identity(&data);
        let name_edit = who.name.clone();
        let mut saved: Settings = storage::load(&data.join("settings.json")).unwrap_or_default();
        // Apply the Windows startup preference on first launch, too.
        #[cfg(target_os="windows")]
        if saved.autostart { if let Err(e)=windows_tray::autostart(true) { eprintln!("Easy autostart: {e}"); } }
        saved.limit = saved.limit.clamp(1, 10000);
        let chats: HashMap<String, Chat> = storage::load::<Vec<SavedChat>>(&data.join("history.json")).unwrap_or_default()
            .into_iter().map(|c| (c.peer.who.id.clone(), Chat { peer: c.peer, seen: None, messages: c.messages })).collect();
        let groups = storage::load::<Vec<groups::Group>>(&data.join("groups.json")).unwrap_or_default();
        let (tx, rx) = mpsc::sync_channel(256);
        let (net, status) = match Network::start_with_downloads(who, data.join("received"), tx, saved.auto_accept,saved.downloads.clone()) {
            Ok(n) => (Some(n), String::new()), Err(e) => (None, net::startup_message(&e)),
        };
        let mut style = (*ctx.style()).clone();
        style.spacing.item_spacing = egui::vec2(6.0, 6.0);
        style.spacing.button_padding = egui::vec2(10.0, 6.0);
        ctx.set_style(style);
        apply_theme(ctx, saved.dark);
        #[cfg(target_os = "windows")]
        let tray = None;
        let device_icons:HashMap<String,u8>=storage::load(&data.join("device-icons.json")).unwrap_or_default();
        Self {
            #[cfg(not(target_os="android"))]
            device_sidebar_width:300.0,
            net, rx, chats, device_icons, device_icon_target:None, message_picks:Default::default(),file_picks:Default::default(),selected: None, draft: String::new(), limit: saved.limit, unlimited: saved.unlimited,
            context_target:None, confirm_delete:None,
            #[cfg(target_os="android")]
            inline_selection:None,
            dark: saved.dark, settings: false, settings_section:0, offers: VecDeque::new(), progress: HashMap::new(),
            status, data, network_retry:Instant::now(), search: String::new(), name_edit, auto_accept: saved.auto_accept, tray_enabled: saved.tray, autostart: saved.autostart, background: saved.background, notifications:saved.notifications, open_on_click:saved.open_on_click, message_select_mode:false,file_select_mode:false, downloads:saved.downloads.clone(), saved, preview: None,
            chat_search: String::new(), show_files: false, inbox_check: Instant::now() - Duration::from_secs(2),
            inflight: HashMap::new(), retry: HashMap::new(),
            groups, group_selected: None, group_new: false, group_name: String::new(), group_members: Default::default(), group_draft: String::new(),
            group_inflight: Default::default(), group_retry: HashMap::new(), speed_testing: false, speed_result: String::new(),
            file_inflight: Default::default(), file_retry: HashMap::new(), file_progress: HashMap::new(),
            gallery: false, gallery_peer:None, gallery_tiles:true, gallery_from_home:false, gallery_search: String::new(), gallery_kind: None, gallery_page: 0, thumbs: HashMap::new(), inline_cache: chat_ui::InlineCache::new(), logo: if cfg!(target_os="android"){None}else{brand::texture(ctx)}, search_open:false,chat_menu:false,chat_filter_open:false,
            #[cfg(target_os="android")]
            composer_geometry:String::new(),
            #[cfg(target_os="android")]
            composer_bottom:0,
            #[cfg(target_os="android")]
            composer_top:0,
            #[cfg(target_os="android")]
            composer_surface_height:0,
            #[cfg(target_os="android")]
            composer_height:52.0,
            #[cfg(target_os="android")]
            composer_y:None,
            #[cfg(target_os="android")]
            composer_ime:false,
            #[cfg(target_os="android")]
            composer_reveal:false,
            #[cfg(target_os="android")]
            repaint_timer:std::sync::mpsc::sync_channel::<Instant>(1).0,
            #[cfg(target_os="android")]
            composer_open:false,
            #[cfg(target_os="android")]
            composer_staged:0,
            #[cfg(target_os="android")]
            composer_rect:None,
            #[cfg(target_os="android")]
            text_pending: None,
            #[cfg(target_os = "windows")]
            recorder: None,
            #[cfg(target_os = "windows")]
            player: None,
            #[cfg(target_os = "windows")]
            tray,
            #[cfg(target_os = "windows")]
            quitting: false,
            #[cfg(target_os = "android")]
            android_app: None,
            #[cfg(target_os = "android")]
            pending_file: None,
            #[cfg(target_os = "android")]
            background_initialized: false,
        }
    }
    fn chat(&mut self, peer: Peer) -> &mut Chat {
        if let Some(n)=&self.net{n.remember(peer.addr);}
        let c = self.chats.entry(peer.who.id.clone()).or_insert_with(|| Chat { peer: peer.clone(), seen: Some(Instant::now()), messages: Vec::new() });
        c.peer = peer; c.seen = Some(Instant::now()); c
    }
    fn save_history(&mut self) -> bool {
        let rows: Vec<_> = self.chats.values().filter(|c| !c.messages.is_empty()).map(|c| SavedChat { peer: c.peer.clone(), messages: c.messages.clone() }).collect();
        match storage::save(&self.data.join("history.json"), &rows) { Ok(()) => true, Err(e) => { self.status = format!("История: {e}"); false } }
    }
    fn copy_local(&mut self,ctx:&egui::Context,text:&str){
        #[cfg(target_os="android")]
        if let Some(app)=&self.android_app{
            if let Err(e)=android_files::copy_text(app,text){self.status=e;}
        }
        #[cfg(not(target_os="android"))]
        {ctx.copy_text(text.to_owned());}
    }
    fn peer_icon(&self,id:&str,name:&str)->u8{self.device_icons.get(id).copied().filter(|v|*v<=3).unwrap_or_else(||chat_ui::device_kind(name))}
    fn set_peer_icon(&mut self,id:&str,value:Option<u8>){
        if !self.chats.contains_key(id){return;}
        let old=self.device_icons.clone();
        match value{Some(k) if k<=3=>{self.device_icons.insert(id.to_owned(),k);},_=>{self.device_icons.remove(id);}}
        if let Err(e)=storage::save(&self.data.join("device-icons.json"),&self.device_icons){self.device_icons=old;self.status=format!("Иконка устройства: {e}");}
    }
    fn delete_local(&mut self,action:LocalAction){
        if let LocalAction::Batch(ref rows,_) = action{
            if rows.iter().any(|(peer,i,key)|self.chats.get(peer).and_then(|c|c.messages.get(*i)).map_or(true,|m|message_stamp(m)!=*key)){
                self.status="Список сообщений изменился. Выберите их ещё раз.".into();return;
            }
        }
        // Never interrupt an in-flight send or delete a file outside our own storage.
        let affected=|peer:&str,i:usize,m:&Message| match &action{
            LocalAction::Chat(id)=>id==peer,
            LocalAction::Message(id,index)=>id==peer&&*index==i,
            LocalAction::File(p)=>matches!(&m.content,Content::File{path,..} if path==p),
            LocalAction::Batch(rows,files)=>rows.iter().any(|(id,index,_)|id==peer&&*index==i)||matches!(&m.content,Content::File{path,..} if files.contains(path)),
        };
        let mut previous=Vec::new();
        for (peer,c) in &self.chats{
            for (i,m) in c.messages.iter().enumerate(){
                if affected(peer,i,m){
                    if m.id.as_ref().map_or(false,|id|self.file_inflight.contains(&(peer.clone(),id.clone()))||self.inflight.get(peer)==Some(id)){
                        self.status="Дождитесь окончания передачи".into();return;
                    }
                    previous.push((peer.clone(),i,m.clone()));
                }
            }
        }
        let physical=match &action{LocalAction::File(p)=>vec![p.clone()],LocalAction::Batch(_,files)=>files.clone(),_=>vec![]};
        for p in &physical{
            if self.groups.iter().any(|g|g.messages.iter().any(|e|matches!(&e.file,Some(Content::File{path,..}) if path==p))){
                self.status="Файл используется в группе".into();return;
            }
        }
        for (peer,i,_) in previous.iter().rev(){
            if let Some(c)=self.chats.get_mut(peer){c.messages.remove(*i);}
        }
        if !self.save_history(){
            for (peer,i,m) in previous{if let Some(c)=self.chats.get_mut(&peer){c.messages.insert(i,m);}}
            return;
        }
        if let LocalAction::Chat(id)=&action{
            if self.selected.as_ref()==Some(id){self.selected=None;self.draft.clear();self.chat_menu=false;self.chat_search.clear();}
            self.chats.remove(id);
        }
        for p in physical{
            self.thumbs.remove(&p);
            if let Ok(real)=p.canonicalize(){
                let owned=["received","imports","voice"].iter().any(|dir|self.data.join(dir).canonicalize().ok().map_or(false,|root|real.starts_with(root)));
                if owned{
                    if let Err(e)=std::fs::remove_file(&real){self.status=format!("История обновлена, файл не удалён: {e}");return;}
                }
            }
            // Desktop files selected from outside Easy remain untouched.
        }
        self.status.clear();
    }
    #[cfg(not(target_os="android"))]
    fn change_downloads(&mut self, policy:net::DownloadSettings){
        let dir=policy.root(&self.data.join("received"));
        let check=(||->std::io::Result<()>{
            std::fs::create_dir_all(&dir)?;
            // A successful directory selection does not imply write permission.
            let probe=dir.join(format!(".druzhok-write-test-{}",uuid::Uuid::new_v4()));
            let file=std::fs::OpenOptions::new().write(true).create_new(true).open(&probe)?;
            drop(file);std::fs::remove_file(probe)?;
            Ok(())
        })();
        if let Err(e)=check{self.status=format!("Папка загрузок: {e}");return;}
        let old=self.downloads.clone();
        self.downloads=policy;
        self.save_settings();
        if self.saved.downloads!=self.downloads{self.downloads=old;}else{self.status.clear();}
    }
    fn save_settings(&mut self) {
        let settings = Settings { dark: self.dark, limit: self.limit, unlimited: self.unlimited, auto_accept: self.auto_accept, tray: self.tray_enabled, autostart: self.autostart, background: self.background, notifications:self.notifications, open_on_click:self.open_on_click, downloads:self.downloads.clone() };
        if settings != self.saved {
            match storage::save(&self.data.join("settings.json"), &settings) {
                Ok(()) => {if let Some(net)=&self.net{net.set_downloads(settings.downloads.clone());}self.saved = settings;},
                Err(e) => self.status = format!("Настройки: {e}"),
            }
        }
    }
    fn queue_text(&mut self, peer: &str, text: String) {
        if text.trim().is_empty() || text.len() > 32 * 1024 {
            self.status = "Сообщение пустое или слишком длинное".into(); return;
        }
        if let Some(c) = self.chats.get_mut(peer) {
            c.messages.push(Message::queued(text));
            if !self.save_history() {
                if let Some(c) = self.chats.get_mut(peer) {
                    if let Some(m) = c.messages.pop() { if let Content::Text(t) = m.content { self.draft = t; } }
                }
            }
        }
    }
    fn dispatch_queue(&mut self) {
        let Some(net) = &self.net else { return; };
        for (key, chat) in &self.chats {
            if !online(chat) || self.inflight.contains_key(key) ||
                self.retry.get(key).map(|t| t.elapsed() < Duration::from_secs(5)).unwrap_or(false) { continue; }
            if let Some(m) = chat.messages.iter().find(|m| m.mine && m.pending && matches!(&m.content,Content::Text(_))) {
                if let (Some(id), Content::Text(text)) = (&m.id, &m.content) {
                    self.inflight.insert(key.clone(), id.clone());
                    net.send_queued(chat.peer.clone(), id.clone(), text.clone());
                }
            }
        }
    }
    fn save_groups(&mut self) -> bool {
        match storage::save(&self.data.join("groups.json"), &self.groups) {
            Ok(()) => true, Err(e) => { self.status = format!("Группы: {e}"); false }
        }
    }
    fn receive_group(&mut self, peer: net::Peer, packet: groups::Packet, file: Option<Content>) -> bool {
        let Some(net) = &self.net else { return false; };
        if !packet.valid(&peer.who.id, &net.who.id) { return true; }
        let existing = self.groups.iter().position(|g| g.info.id == packet.group.id);
        if let Some(i) = existing {
            if !self.groups[i].info.same_members(&packet.group) { return true; }
            if self.groups[i].messages.iter().any(|e| e.packet.id == packet.id && e.sender.id == peer.who.id) { return true; }
            self.groups[i].messages.push(groups::Entry { packet, sender: peer.who, pending: vec![], file, file_errors: Default::default() });
            if self.save_groups() { true } else { self.groups[i].messages.pop(); false }
        } else {
            self.groups.push(groups::Group { info: packet.group.clone(), messages: vec![groups::Entry { packet, sender: peer.who, pending: vec![], file, file_errors: Default::default() }] });
            if self.save_groups() { true } else { self.groups.pop(); false }
        }
    }
    fn dispatch_groups(&mut self) {
        let Some(net) = &self.net else { return; };
        let mut busy = std::collections::HashSet::new();
        for (g,p,_) in &self.group_inflight { busy.insert((g.clone(),p.clone())); }
        for g in &self.groups {
            for e in &g.messages {
                if e.file.is_some() { continue; }
                for peer in &e.pending {
                    if self.group_inflight.len() >= 8 { return; }
                    let pair = (g.info.id.clone(),peer.clone());
                    if busy.contains(&pair) || self.group_retry.get(&pair).map(|t|t.elapsed()<Duration::from_secs(5)).unwrap_or(false) { continue; }
                    if let Some(c) = self.chats.get(peer).filter(|c|online(c)) {
                        busy.insert(pair);
                        self.group_inflight.insert((g.info.id.clone(),peer.clone(),e.packet.id.clone()));
                        net.send_group(c.peer.clone(), e.packet.clone());
                    }
                }
            }
        }
    }
    fn create_group_ui(&mut self, ctx: &egui::Context, safe: egui::Rect) {
        if !self.group_new { return; }
        let mut open = true;
        let mut create = false;
        egui::Window::new("Новая группа").open(&mut open).constrain_to(safe).show(ctx, |ui| {
            ui.label("Название");
            field!(self,ui,group_name,"Название группы",ui.available_width(),34.0,native_input::Target::GroupName);
            ui.label("Выберите от 2 до 15 устройств");
            egui::ScrollArea::vertical().max_height((safe.height()*0.5).max(100.0)).show(ui, |ui| {
                let mut devices: Vec<_> = self.chats.values().collect();
                devices.sort_by_key(|c|c.peer.who.name.to_lowercase());
                for c in devices {
                    let id = &c.peer.who.id;
                    let mut enabled = self.group_members.contains(id);
                    if ui.checkbox(&mut enabled, format!("{} · {}", c.peer.who.name, if online(c) {"в сети"} else {"не в сети"})).changed() {
                        if enabled && self.group_members.len() < 15 { self.group_members.insert(id.clone()); }
                        if !enabled { self.group_members.remove(id); }
                    }
                }
            });
            create = ui.add_enabled(self.net.is_some() && self.group_members.len() >= 2 && !self.group_name.trim().is_empty() && self.group_name.trim().len() <= 128,egui::Button::new("Создать")).clicked();
        });
        self.group_new = open;
        if create {
            if let Some(net) = &self.net {
                let mut members = vec![net.who.clone()];
                members.extend(self.group_members.iter().filter_map(|id|self.chats.get(id).map(|c|c.peer.who.clone())));
                let info = groups::GroupInfo { id: uuid::Uuid::new_v4().to_string(), name: self.group_name.trim().into(), members };
                self.groups.push(groups::Group { info: info.clone(), messages: vec![] });
                if self.save_groups() {
                    self.group_selected = Some(info.id); self.selected = None; self.group_draft.clear();
                    self.group_new = false; self.group_members.clear(); self.group_name.clear();
                } else { self.groups.pop(); }
            }
        }
    }
    fn group_ui(&mut self, ui: &mut egui::Ui, narrow: bool) {
        let Some(key) = self.group_selected.clone() else { return; };
        let Some(i) = self.groups.iter().position(|g|g.info.id==key) else { self.group_selected = None; return; };
        let own = self.net.as_ref().map(|n|n.who.clone());
        ui.horizontal(|ui| {
            if narrow && chat_ui::icon(ui,"back",true).clicked() { self.group_selected = None; }
            ui.heading(&self.groups[i].info.name);
        });
        let g = &self.groups[i];
        ui.label(RichText::new(format!("{} участников · {}",g.info.members.len(),g.info.members.iter().map(|m|m.name.as_str()).collect::<Vec<_>>().join(", "))).weak().small());
        let room = (ui.available_height()-84.0).max(40.0);
        let mut action: Option<(String,PathBuf,u8)> = None;
        let mut retry_file: Option<String> = None;
        egui::ScrollArea::vertical().id_salt(("group",&key)).max_height(room).stick_to_bottom(true).show(ui, |ui| {
            if g.messages.is_empty() { ui.label("Напишите сообщение: группа появится у участников после доставки."); }
            for e in &g.messages {
                let mine = own.as_ref().map(|n|n.id==e.sender.id).unwrap_or(false);
                ui.with_layout(if mine { egui::Layout::right_to_left(egui::Align::Min) } else { egui::Layout::left_to_right(egui::Align::Min) }, |ui| {
                    let fill = if mine { chat_ui::outgoing(self.dark) } else {ui.visuals().widgets.inactive.bg_fill};
                    egui::Frame::new().fill(fill).corner_radius(12).inner_margin(10).show(ui, |ui| {
                        ui.set_max_width((ui.available_width()*0.8).max(70.0));
                        ui.vertical(|ui| {
                            ui.label(RichText::new(&e.sender.name).strong().small());
                            if let Some(Content::File {name,path,len})=&e.file {
                                ui.label(RichText::new(name).strong());
                                ui.label(format!("{:.2} МБ",*len as f64/1e6));
                                let kind=Kind::from_name(name);
                                if self.inline_cache.show(ui,path,kind,
                                    #[cfg(target_os="android")] self.android_app.as_ref(),
                                    #[cfg(target_os="android")] &self.data).0 {
                                    action=Some((name.clone(),path.clone(),if kind==Kind::Photo {0} else {1}));
                                }
                                ui.horizontal_wrapped(|ui| {
                                    if kind==Kind::Photo && ui.button("Смотреть").clicked() {action=Some((name.clone(),path.clone(),0));}
                                    if matches!(kind,Kind::Audio|Kind::Video) && ui.button("Играть").clicked() {action=Some((name.clone(),path.clone(),1));}
                                    if ui.button(if cfg!(target_os="android") {"Сохранить как…"} else {"Папка"}).clicked() {action=Some((name.clone(),path.clone(),2));}
                                });
                                if mine {
                                    for peer in &e.pending {
                                        let who=g.info.members.iter().find(|m|&m.id==peer).map(|m|m.name.as_str()).unwrap_or("Устройство");
                                        if let Some(error)=e.file_errors.get(peer) {ui.label(RichText::new(format!("{who}: {error}")).weak().small());}
                                        else if let Some((done,total,mbps))=self.file_progress.get(&(peer.clone(),e.packet.id.clone())) {
                                            ui.add(egui::ProgressBar::new(if *total==0 {1.0} else {*done as f32 / *total as f32}).text(format!("{who} · {:.1} Мбит/с",mbps)));
                                        } else {ui.label(RichText::new(format!("{who}: ожидание")).weak().small());}
                                    }
                                    if !e.file_errors.is_empty() && ui.button("Повторить").clicked() {retry_file=Some(e.packet.id.clone());}
                                }
                            } else { ui.add(egui::Label::new(&e.packet.text).wrap()); }
                            if mine { ui.label(RichText::new(if e.pending.is_empty() {"Доставлено всем".into()} else {format!("Ожидают: {}",e.pending.len())}).weak().small()); }
                        });
                    });
                });
            }
        });
        if let Some(mid)=retry_file {
            if let Some(e)=self.groups[i].messages.iter_mut().find(|e|e.packet.id==mid) {e.file_errors.clear();}
            self.save_groups();
        }
        if let Some((name,path,what))=action {
            match what {
                0=>self.preview_image(ui.ctx(),name,path),
                1=>self.play_media(name,path),
                _=>{
                    #[cfg(target_os="android")]
                    self.export_android(&name,&path);
                    #[cfg(not(target_os="android"))]
                    if let Some(folder)=path.parent() {if let Err(e)=open_folder(folder) {self.status=e.to_string();}}
                }
            }
        }
        #[cfg(not(target_os="android"))]
        {
            let files: Vec<_>=ui.ctx().input(|i|i.raw.dropped_files.iter().filter_map(|f|f.path.clone()).collect());
            if !files.is_empty() {self.send_files(&key,files);}
        }
        let mut send = false;
        ui.horizontal(|ui| {
            if ui.button("+").clicked() {
                #[cfg(not(target_os="android"))]
                if let Some(paths)=rfd::FileDialog::new().pick_files() {self.send_files(&key,paths);}
                #[cfg(target_os="android")]
                self.pick_android(key.clone());
            }
            let width = (ui.available_width()-62.0).max(40.0);
            let input = field!(self,ui,group_draft,"Сообщение группе",width,40.0,native_input::Target::GroupDraft(key.clone()));
            send = chat_ui::icon(ui,"send",true).clicked() || (input.lost_focus() && ui.input(|i|i.key_pressed(egui::Key::Enter)));
        });
        if send {
            if let Some(sender) = own {
                let text = self.group_draft.trim();
                if text.is_empty() { return; }
                if text.len() > 16*1024 { self.status = "Сообщение слишком длинное".into(); return; }
                let info = self.groups[i].info.clone();
                let pending = info.members.iter().filter(|m|m.id!=sender.id).map(|m|m.id.clone()).collect();
                let packet = groups::Packet {group:info,id:uuid::Uuid::new_v4().to_string(),text:text.into(),time:groups::now()};
                self.groups[i].messages.push(groups::Entry {packet,sender,pending,file:None,file_errors:Default::default()});
                if self.save_groups() { self.group_draft.clear(); } else {self.groups[i].messages.pop();}
            }
        }
    }
    fn poll_inbox(&mut self, ctx: &egui::Context) {
        if self.inbox_check.elapsed() < Duration::from_millis(400) { return; }
        self.inbox_check = Instant::now();
        let Ok(entries) = std::fs::read_dir(self.data.join("inbox")) else { return; };
        let mut items: Vec<_> = entries.flatten().map(|e| e.path()).filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json")).filter_map(|p| storage::load::<storage::InboxItem>(&p).ok().map(|item| (p, item))).collect();
        items.sort_by_key(|(_, item)| item.message.time);
        for (path, item) in items {
            if let Some(packet) = item.group {
                if self.receive_group(item.peer, packet, match item.message.content { c @ Content::File { .. } => Some(c), _ => None }) { let _ = std::fs::remove_file(path); }
                else { break; }
                continue;
            }
            let key = item.peer.who.id.clone();
            self.chat(item.peer.clone());
            let id = item.message.id.clone();
            let duplicate = self.chats.get(&key).map(|c| c.messages.iter().any(|m| !m.mine && m.id == id)).unwrap_or(false);
            if duplicate { let _ = std::fs::remove_file(path); continue; }
            let sender=item.peer.who.name.clone();
            let notice=match &item.message.content{Content::Text(t)=>t.chars().take(500).collect::<String>(),Content::File{name,..}=>format!("Файл: {name}")};
            let notice_key=path.file_name().and_then(|n|n.to_str()).unwrap_or("").to_owned();
            let c = self.chats.entry(key.clone()).or_insert_with(|| Chat { peer: item.peer, seen: None, messages: Vec::new() });
            c.messages.push(item.message);
            if self.save_history() {
                let _ = std::fs::remove_file(path);
                self.progress.remove(&key);
                // Keep device list open until user selects a chat.
                #[cfg(target_os = "windows")]
                if self.notifications&&(!ctx.input(|i|i.focused)||self.selected.as_ref()!=Some(&key)||self.gallery){
                    if let Some(tray)=&self.tray{tray.notify(&sender,&notice);}
                    if !ctx.input(|i|i.focused){ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Informational));}
                }
                #[cfg(target_os="android")]
                if let Some(app)=&self.android_app{let _=android_files::notify_incoming(app,&notice_key,&key,&sender,&notice);}
            } else {
                if let Some(c) = self.chats.get_mut(&key) { c.messages.pop(); }
                break;
            }
        }
    }
    fn network_log(&self,text:&str){
        use std::io::Write;
        let path=self.data.join("network.log");
        if std::fs::metadata(&path).map(|m|m.len()>1024*1024).unwrap_or(false){let _=std::fs::remove_file(&path);}
        if let Ok(mut out)=std::fs::OpenOptions::new().append(true).create(true).open(path){
            let time=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs();
            let _=writeln!(out,"{time} {text}");
        }
    }
    fn retry_network(&mut self){
        if self.net.is_some()||self.network_retry.elapsed()<Duration::from_secs(4){return;}
        self.network_retry=Instant::now();
        let (tx,rx)=mpsc::sync_channel(256);
        match Network::start_with_downloads(net::identity(&self.data),self.data.join("received"),tx,self.auto_accept,self.downloads.clone()){
            Ok(n)=>{self.rx=rx;self.net=Some(n);self.status.clear();self.network_log("Network recovered");}
            Err(e)=>{let msg=net::startup_message(&e);if self.status!=msg{self.network_log(&format!("{msg}: {e}"));self.status=msg;}}
        }
    }
    fn poll(&mut self, ctx: &egui::Context) {
        self.retry_network();
        let mut dirty = false;
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Event::Seen(p) => { self.chat(p); }
                Event::Message(p, text, mine) => {
                    let id = p.who.id.clone();
                    self.chat(p).messages.push(Message::new(Content::Text(text), mine));
                    dirty = true;
                    if self.selected.is_none() { self.selected = Some(id); }
                }
                Event::Delivery { peer, id, ok } => {
                    self.inflight.remove(&peer);
                    if ok {
                        if let Some(c) = self.chats.get_mut(&peer) {
                            if let Some(m) = c.messages.iter_mut().find(|m| m.mine && m.id.as_deref() == Some(id.as_str())) { m.pending = false; }
                        }
                        if !self.save_history() {
                            if let Some(c) = self.chats.get_mut(&peer) {
                                if let Some(m) = c.messages.iter_mut().find(|m| m.mine && m.id.as_deref() == Some(id.as_str())) { m.pending = true; }
                            }
                            self.retry.insert(peer, Instant::now());
                        } else { self.retry.remove(&peer); }
                    } else { self.retry.insert(peer, Instant::now()); }
                }
                Event::GroupDelivery { group, peer, id, ok } => {
                    self.group_inflight.remove(&(group.clone(),peer.clone(),id.clone()));
                    let pair = (group.clone(),peer.clone());
                    if ok {
                        if let Some(i) = self.groups.iter().position(|g|g.info.id==group) {
                            if let Some(j) = self.groups[i].messages.iter().position(|e|e.packet.id==id) {
                                let previous = self.groups[i].messages[j].pending.clone();
                                self.groups[i].messages[j].pending.retain(|p|p!=&peer);
                                if !self.save_groups() { self.groups[i].messages[j].pending = previous; self.group_retry.insert(pair,Instant::now()); }
                                else { self.group_retry.remove(&pair); }
                            }
                        }
                    } else { self.group_retry.insert(pair,Instant::now()); }
                }
                Event::FileResult { peer, id, group, outcome } => {
                    let key = (peer.clone(),id.clone());
                    self.file_inflight.remove(&key);
                    self.file_progress.remove(&key);
                    let (done,paused) = match outcome {
                        transfer::Outcome::Done => {self.file_retry.remove(&key);if self.status.starts_with("Передача прервана, повторим:"){self.status.clear();}(true,None)},
                        transfer::Outcome::Paused(e) => (false,Some(e)),
                        transfer::Outcome::Retry(e) => { self.network_log(&format!("Send {peer}/{id}: {e}"));self.status = format!("Передача прервана, повторим: {e}"); self.file_retry.insert(key.clone(),Instant::now()); (false,None) },
                    };
                    if done || paused.is_some() {
                        if let Some(gid) = group {
                            if let Some(i) = self.groups.iter().position(|g|g.info.id==gid) {
                                if let Some(j) = self.groups[i].messages.iter().position(|e|e.packet.id==id) {
                                    let old = self.groups[i].messages[j].clone();
                                    let e = &mut self.groups[i].messages[j];
                                    if done { e.pending.retain(|p|p!=&peer); e.file_errors.remove(&peer); }
                                    if let Some(error) = paused { e.file_errors.insert(peer.clone(),error); }
                                    if !self.save_groups() { self.groups[i].messages[j]=old; self.file_retry.insert(key.clone(),Instant::now()); }
                                }
                            }
                        } else if let Some(c) = self.chats.get_mut(&peer) {
                            if let Some(i) = c.messages.iter().position(|m|m.id.as_deref()==Some(id.as_str()) && m.mine) {
                                let old = c.messages[i].clone();
                                if done { c.messages[i].pending=false; c.messages[i].file_error=None; }
                                if let Some(error) = paused { c.messages[i].file_error=Some(error); }
                                if !self.save_history() { if let Some(c)=self.chats.get_mut(&peer) { c.messages[i]=old; } self.file_retry.insert(key.clone(),Instant::now()); }
                            }
                        }
                    }
                }
                Event::FileProgress { peer,id,done,total,mbps } => {
                    self.file_progress.insert((peer,id),(done,total,mbps));
                }
                Event::SpeedResult { peer, result } => {
                    self.speed_testing = false;
                    self.speed_result = match result { Ok(v)=>format!("{} · {:.1} Мбит/с (TCP, 16 МиБ)",peer,v),Err(e)=>format!("{} · тест не удался: {}",peer,e) };
                }
                Event::Attachment { peer, name, path, len, mine } => {
                    let id = peer.who.id.clone();
                    self.chat(peer).messages.push(Message::new(Content::File { name, path, len }, mine));
                    self.progress.remove(&id);
                    dirty = true;
                    if self.selected.is_none() { self.selected = Some(id); }
                }
                Event::Offer { peer, name, len, reply } => self.offers.push_back(Offer { peer, name, len, reply }),
                Event::Progress { peer, done, total, mbps } => { self.progress.insert(peer, (done, total, mbps)); }
                Event::Error(s) => {self.network_log(&s);self.status = s;},
            }
        }
        if dirty { self.save_history(); }
        self.poll_inbox(ctx);
        self.dispatch_queue();
        self.dispatch_groups();
        self.dispatch_files();
    }
    fn list(&mut self,ui:&mut egui::Ui) {
        if self.search_open {
            field!(self,ui,search,"Поиск устройства",ui.available_width(),34.0,native_input::Target::Search);
            ui.add_space(6.0);
        }
        let query=self.search.trim().to_lowercase();
        let mut keys:Vec<_>=self.chats.keys().filter(|k|self.chats[*k].peer.who.name.to_lowercase().contains(&query)).cloned().collect();
        keys.sort_by_key(|k|(!online(&self.chats[k]),std::cmp::Reverse(self.chats[k].messages.last().map(|m|m.time).unwrap_or(0)),self.chats[k].peer.who.name.to_lowercase()));
        let scroll=egui::ScrollArea::vertical().auto_shrink([false,false]);
        #[cfg(not(target_os="android"))]
        let scroll=scroll.drag_to_scroll(true);
        #[cfg(target_os="android")]
        let motion_id=egui::Id::new("device-list-kinetic");
        #[cfg(target_os="android")]
        let (motion,forced)=chat_ui::Kinetic::prepare(ui,motion_id,false);
        #[cfg(target_os="android")]
        let scroll=if let Some(offset)=forced{scroll.drag_to_scroll(false).vertical_scroll_offset(offset)}else{scroll.drag_to_scroll(false)};
        let shown=scroll.show(ui,|ui|{
            if keys.is_empty(){ui.label(RichText::new(if query.is_empty(){"Поиск устройств…"}else{"Нет совпадений"}).weak());}
            for k in keys{
                let c=&self.chats[&k];let connected=online(c);let selected=self.selected.as_ref()==Some(&k);
                let subtitle:String=c.messages.last().map(|m|m.summary().chars().take(38).collect()).unwrap_or_default();
                let color=if selected {if self.dark{Color32::from_rgb(55,100,61)}else{Color32::from_rgb(225,242,203)}} else if self.dark{Color32::from_rgb(65,70,64)}else{Color32::from_rgb(244,239,229)};
                let frame=egui::Frame::new().fill(color).corner_radius(12).inner_margin(if cfg!(target_os="android"){10}else{7});
                let mut folder_clicked=false;let mut folder_rect=None;let mut avatar_rect=None;let mut avatar_clicked=false;
                let response=frame.show(ui,|ui|{
                    ui.set_width((ui.available_width()-2.0).max(0.0));
                    ui.horizontal(|ui|{
                        if !cfg!(target_os="android"){ui.spacing_mut().item_spacing=egui::vec2(6.0,2.0);}
                        let avatar=chat_ui::device_with_kind(ui,self.peer_icon(&k,&c.peer.who.name),if cfg!(target_os="android"){46.0}else{38.0}).on_hover_text("Изменить иконку устройства");avatar_rect=Some(avatar.rect);avatar_clicked=avatar.clicked();
                        let text_width=(ui.available_width()-42.0-ui.spacing().item_spacing.x-2.0).max(0.0);
                        ui.allocate_ui_with_layout(egui::vec2(text_width,0.0),egui::Layout::top_down(egui::Align::Min),|ui|{
                            ui.set_width(text_width);
                            if !cfg!(target_os="android"){ui.spacing_mut().item_spacing.y=1.0;ui.spacing_mut().interact_size.y=16.0;}
                            ui.add(egui::Label::new(RichText::new(&c.peer.who.name).size(15.0).strong()).truncate());
                            chat_ui::presence(ui,connected);
                            if !subtitle.is_empty(){ui.add(egui::Label::new(RichText::new(subtitle).size(12.0).color(if self.dark{Color32::from_rgb(183,190,199)}else{Color32::from_rgb(85,94,105)})).truncate());}
                        });
                        let f=chat_ui::icon(ui,"folder",true).on_hover_text("Файлы устройства");folder_rect=Some(f.rect);folder_clicked=f.clicked();
                    });
                }).response;
                let mut clickable=response.rect;if let Some(r)=folder_rect{clickable.max.x=r.min.x.max(clickable.min.x);}if let Some(r)=avatar_rect{clickable.min.x=r.max.x.min(clickable.max.x);}
                if avatar_clicked{self.device_icon_target=Some(k.clone());}
                let click=ui.interact(clickable,egui::Id::new(("device", &k)),egui::Sense::click());
                #[cfg(target_os="android")]
                {
                    let marker=egui::Id::new(("device-layout-log",&k));
                    if !ui.ctx().data(|d|d.get_temp::<bool>(marker).unwrap_or(false)){
                        let center=response.rect.center();let p=ui.ctx().pixels_per_point();
                        android_log(&format!("Device row at {},{}",(center.x*p).round() as i32,(center.y*p).round() as i32));
                        ui.ctx().data_mut(|d|d.insert_temp(marker,true));
                    }
                }
                if selected||click.hovered(){ui.painter().rect_stroke(response.rect,15.0,egui::Stroke::new(1.0,accent(self.dark)),egui::StrokeKind::Inside);}
                #[cfg(target_os="android")]
                if click.secondary_clicked(){self.context_target=Some(ContextTarget::Chat(k.clone()));}
                #[cfg(not(target_os="android"))]
                click.context_menu(|ui|{
                    if ui.button("Открыть чат").clicked(){self.gallery=false;self.group_selected=None;self.selected=Some(k.clone());self.message_picks.clear();self.message_select_mode=false;self.file_picks.clear();self.file_select_mode=false;self.draft.clear();self.chat_search.clear();self.show_files=false;self.chat_filter_open=false;self.chat_menu=false;ui.close_menu();}
                    if ui.button("Файлы устройства").clicked(){folder_clicked=true;ui.close_menu();}
                    if ui.button("Изменить иконку").clicked(){self.device_icon_target=Some(k.clone());ui.close_menu();}
                    ui.separator();
                    if ui.button("Удалить чат…").clicked(){self.confirm_delete=Some(LocalAction::Chat(k.clone()));ui.close_menu();}
                });
                if folder_clicked{self.group_selected=None;self.open_gallery(Some(k.clone()),true);}
                if click.clicked()&&!click.secondary_clicked(){self.message_picks.clear();self.message_select_mode=false;self.file_picks.clear();self.file_select_mode=false;self.gallery=false;self.group_selected=None;self.selected=Some(k);self.chat_search.clear();self.show_files=false;self.chat_menu=false;self.chat_filter_open=false;self.draft.clear();}
                ui.add_space(if cfg!(target_os="android"){3.0}else{1.0});
            }
        });
        #[cfg(target_os="android")]
        motion.finish(ui.ctx(),motion_id,shown.inner_rect,shown.content_size.y,shown.state.offset.y);
        #[cfg(not(target_os="android"))]
        let _=shown;
    }
    fn send_files(&mut self, target: &str, paths: Vec<PathBuf>) {
        let Some(net) = &self.net else { self.status="Сеть недоступна. Дождитесь подключения и повторите отправку.".into();return; };
        let sender = net.who.clone();
        let mut attachments = Vec::new();
        for path in paths {
            let Some(name) = path.file_name().and_then(|v|v.to_str()).map(str::to_owned) else { continue; };
            let Ok(meta) = std::fs::metadata(&path) else { self.status = "Файл недоступен".into(); continue; };
            if !meta.is_file() || meta.len()>64*1024*1024*1024 { self.status = "Неподдерживаемый файл".into(); continue; }
            attachments.push(Content::File { name,path,len:meta.len() });
        }
        if attachments.is_empty() { return; }
        if let Some(i) = self.groups.iter().position(|g|g.info.id==target) {
            let info = self.groups[i].info.clone();
            let before = self.groups[i].messages.len();
            for content in attachments {
                let name = match &content {Content::File {name,..}=>name.clone(),_=>unreachable!()};
                let packet = groups::Packet {group:info.clone(),id:uuid::Uuid::new_v4().to_string(),text:name,time:groups::now()};
                let pending = info.members.iter().filter(|m|m.id!=sender.id).map(|m|m.id.clone()).collect();
                self.groups[i].messages.push(groups::Entry {packet,sender:sender.clone(),pending,file:Some(content),file_errors:Default::default()});
            }
            if !self.save_groups() { self.groups[i].messages.truncate(before); }
        } else if let Some(c) = self.chats.get_mut(target) {
            let before = c.messages.len();
            for content in attachments {
                let mut m = Message::new(content,true);
                m.id=Some(uuid::Uuid::new_v4().to_string()); m.pending=true;
                c.messages.push(m);
            }
            if !self.save_history() { if let Some(c)=self.chats.get_mut(target) { c.messages.truncate(before); } }
        }
    }
    fn dispatch_files(&mut self) {
        let Some(net) = &self.net else { return; };
        let limit=if self.unlimited {0} else {self.limit};
        let ready=|k:&(String,String),retry:&HashMap<(String,String),Instant>| !retry.get(k).map(|t|t.elapsed()<Duration::from_secs(5)).unwrap_or(false);
        let mut busy: std::collections::HashSet<_> = self.file_inflight.iter().map(|(p,_)|p.clone()).collect();
        for (peer,c) in &self.chats {
            if self.file_inflight.len()>=4 {return;}
            if !online(c) || busy.contains(peer) {continue;}
            for m in &c.messages {
                if !m.mine || !m.pending || m.file_error.is_some() {continue;}
                let (Some(id),Content::File {name,path,len})=(&m.id,&m.content) else {continue;};
                let key=(peer.clone(),id.clone());
                if !ready(&key,&self.file_retry) {continue;}
                self.file_inflight.insert(key); busy.insert(peer.clone());
                net.send_resumable(c.peer.clone(),id.clone(),path.clone(),name.clone(),*len,None,m.time,limit);
                break;
            }
        }
        for g in &self.groups {
            for e in &g.messages {
                let Some(Content::File {name,path,len})=&e.file else {continue;};
                for peer in &e.pending {
                    if self.file_inflight.len()>=4 {return;}
                    if busy.contains(peer) || e.file_errors.contains_key(peer) {continue;}
                    let Some(c)=self.chats.get(peer).filter(|c|online(c)) else {continue;};
                    let key=(peer.clone(),e.packet.id.clone());
                    if !ready(&key,&self.file_retry) {continue;}
                    self.file_inflight.insert(key);busy.insert(peer.clone());
                    net.send_resumable(c.peer.clone(),e.packet.id.clone(),path.clone(),name.clone(),*len,Some(g.info.clone()),e.packet.time,limit);
                }
            }
        }
    }
    fn preview_image(&mut self, ctx: &egui::Context, name: String, path: PathBuf) {
        let result = (|| -> Result<egui::TextureHandle, Box<dyn std::error::Error>> {
            let img = media::image(&path, 1600)?;
            let size = [img.width() as usize, img.height() as usize];
            Ok(ctx.load_texture("attachment-preview", egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()), egui::TextureOptions::LINEAR))
        })();
        match result { Ok(t) => self.preview = Some((name, t)), Err(e) => self.status = format!("Предпросмотр: {e}") }
    }
    fn play_media(&mut self, name: String, path: PathBuf) {
        if !path.is_file() { self.status = "Файл не найден".into(); return; }
        let kind = Kind::from_name(&name);
        #[cfg(target_os = "android")]
        if let Some(app) = &self.android_app {
            if let Err(e) = android_files::play(app, &name, &path, kind == Kind::Video) { self.status = e; }
        }
        #[cfg(target_os = "windows")]
        {
            if kind == Kind::Audio {
                self.player = None;
                match windows_media::Player::start(&path, name) {
                    Ok(p) => self.player = Some(p),
                    Err(e) => { self.status = format!("Встроенный плеер: {e}"); }
                }
            } else if let Err(e) = open_media(&path) { self.status = e.to_string(); }
        }
        #[cfg(not(any(target_os = "windows", target_os = "android")))]
        if let Err(e) = open_media(&path) { self.status = e.to_string(); }
    }
    fn voice(&mut self, peer: String) {
        #[cfg(target_os = "android")]
        {
            if self.pending_file.is_some() { self.status = "Дождитесь завершения операции".into(); return; }
            if let Some(app) = &self.android_app {
                match android_files::voice(app, peer) {
                    Ok(p) => self.pending_file = Some(p),
                    Err(e) => self.status = e,
                }
            }
        }
        #[cfg(target_os = "windows")]
        {
            if self.recorder.is_some() { return; }
            match windows_media::Recorder::start(&self.data.join("voice"), peer) {
                Ok(r) => { self.recorder = Some(r); self.status.clear(); },
                Err(e) => self.status = e,
            }
        }
    }
    #[cfg(not(target_os="android"))]
    fn settings_page(&mut self, ui:&mut egui::Ui, ctx:&egui::Context) {
        let height=ui.available_height();
        let width=ui.available_width();
        ui.spacing_mut().item_spacing=egui::vec2(10.0,8.0);
        ui.horizontal(|ui|{
            let nav_width=180.0_f32.min((width*0.30).max(145.0));
            ui.allocate_ui_with_layout(
                egui::vec2(nav_width,height),
                egui::Layout::top_down(egui::Align::Min),
                |nav|{
                    nav.spacing_mut().item_spacing.y=8.0;
                    nav.add_space(8.0);
                    nav.label(RichText::new("РАЗДЕЛЫ").weak().size(12.0));
                    nav.separator();
                    for (index,label) in [
                        (0,"Тема"),
                        (1,"Устройство"),
                        (2,"Сообщения и файлы"),
                        (3,"Скорость"),
                        (4,"Хранилище"),
                        (5,"О приложении"),
                    ] {
                        if nav.add_sized(
                            egui::vec2(nav.available_width(),38.0),
                            egui::Button::new(label).selected(self.settings_section==index)
                        ).clicked(){self.settings_section=index;}
                    }
                }
            );
            ui.separator();
            let content_width=ui.available_width().max(1.0);
            ui.allocate_ui_with_layout(
                egui::vec2(content_width,height),
                egui::Layout::top_down(egui::Align::Min),
                |content|{
                    content.spacing_mut().item_spacing.y=13.0;
                    content.spacing_mut().interact_size.y=34.0;
                    content.spacing_mut().button_padding=egui::vec2(12.0,8.0);
                    content.spacing_mut().icon_width=22.0;
                    content.spacing_mut().icon_spacing=10.0;
                    for (kind,font) in &mut content.style_mut().text_styles {
                        font.size=match kind {
                            egui::TextStyle::Heading=>24.0,
                            egui::TextStyle::Small=>14.0,
                            _=>17.0
                        };
                    }
                    egui::ScrollArea::vertical().auto_shrink([false,false]).show(content,|page|{
                        let title=match self.settings_section {
                            0=>"Тема",
                            1=>"Устройство",
                            2=>"Сообщения и файлы",
                            3=>"Скорость",
                            4=>"Хранилище",
                            _=>"О приложении",
                        };
                        page.add_space(5.0);
                        page.heading(title);
                        page.separator();
                        match self.settings_section {
                            0=>{
                                page.label("Оформление приложения");
                                let old=self.dark;
                                page.horizontal(|ui|{
                                    ui.selectable_value(&mut self.dark,false,"Светлая");
                                    ui.selectable_value(&mut self.dark,true,"Тёмная");
                                });
                                if old!=self.dark{apply_theme(ctx,self.dark);}
                            }
                            1=>{
                                page.label("Имя устройства");
                                field!(self,page,name_edit,"Имя устройства",page.available_width().min(440.0),36.0,native_input::Target::Name);
                                if page.button("Сохранить имя").clicked(){
                                    if let Some(n)=&mut self.net{
                                        if let Err(e)=n.rename(&self.data,&self.name_edit){self.status=e.to_string();}
                                        else{self.name_edit=n.who.name.clone();}
                                    }
                                }
                            }
                            2=>{
                                page.checkbox(&mut self.open_on_click,"Открывать файлы нажатием");
                                if page.checkbox(&mut self.auto_accept,"Автоматически принимать файлы").changed(){
                                    if let Some(n)=&self.net{n.set_auto_accept(self.auto_accept);}
                                }
                                #[cfg(target_os="windows")]
                                {
                                    page.separator();
                                    page.checkbox(&mut self.notifications,"Уведомления");
                                    page.add_enabled(self.tray.is_some(),egui::Checkbox::new(&mut self.tray_enabled,"Работа в фоне"));
                                    let mut desired=self.autostart;
                                    if page.checkbox(&mut desired,"Запускать вместе с Windows").changed(){
                                        match windows_tray::autostart(desired){
                                            Ok(())=>self.autostart=desired,
                                            Err(e)=>self.status=format!("Автозапуск: {e}"),
                                        }
                                    }
                                }
                            }
                            3=>{
                                page.label("Исходящая скорость (на файл)");
                                page.selectable_value(&mut self.unlimited,true,"Без ограничений");
                                page.selectable_value(&mut self.unlimited,false,"Ограничить скорость");
                                if self.unlimited{
                                    page.label(RichText::new("Максимум возможностей вашей сети").weak());
                                }else{
                                    page.add(egui::Slider::new(&mut self.limit,1..=10000).logarithmic(true).suffix(" Мбит/с"));
                                }
                                page.label(RichText::new("Применяется к новым передачам").weak().small());
                            }
                            4=>{
                                page.label("Папка загрузок");
                                let folder=self.downloads.root(&self.data.join("received"));
                                page.add(egui::Label::new(RichText::new(folder.display().to_string()).small()).wrap());
                                page.horizontal_wrapped(|ui|{
                                    if ui.button("Выбрать папку…").clicked(){
                                        if let Some(path)=rfd::FileDialog::new().set_directory(&folder).pick_folder(){
                                            let mut next=self.downloads.clone();next.folder=Some(path);self.change_downloads(next);
                                        }
                                    }
                                    if ui.button("Открыть папку").clicked(){
                                        if let Err(e)=std::fs::create_dir_all(&folder).and_then(|_|open_folder(&folder)){
                                            self.status=format!("Папка загрузок: {e}");
                                        }
                                    }
                                    if ui.add_enabled(self.downloads.folder.is_some(),egui::Button::new("По умолчанию")).clicked(){
                                        let mut next=self.downloads.clone();next.folder=None;self.change_downloads(next);
                                    }
                                });
                                let mut per=self.downloads.per_device;
                                if page.checkbox(&mut per,"Отдельные папки для устройств").changed(){
                                    let mut next=self.downloads.clone();next.per_device=per;self.change_downloads(next);
                                }
                                page.label(RichText::new("Только для новых передач. Старые файлы остаются на месте.").small().weak());
                            }
                            _=>{
                                page.label(format!("Дружок {}",env!("CARGO_PKG_VERSION")));
                                page.label(format!("Файлы: {}",self.downloads.root(&self.data.join("received")).display()));
                                if page.button("Открыть журнал сети").clicked(){
                                    let path=self.data.join("network.log");
                                    if !path.exists(){let _=std::fs::write(&path,"");}
                                    if let Err(e)=open_media(&path){self.status=e.to_string();}
                                }
                                page.separator();
                                page.label(RichText::new("Предварительная версия: трафик не зашифрован.").weak().small());
                            }
                        }
                    });
                }
            );
        });
        self.save_settings();
    }
    fn open_gallery(&mut self,peer:Option<String>,from_home:bool){self.message_picks.clear();self.message_select_mode=false;self.file_picks.clear();self.file_select_mode=false;self.gallery=true;self.gallery_peer=peer;self.gallery_from_home=from_home;self.gallery_search.clear();self.gallery_kind=None;self.gallery_page=0;}
    fn gallery_ui(&mut self, ui:&mut egui::Ui) {
        if !self.gallery { return; }
        let ctx=ui.ctx().clone();
        let mut action: Option<(String, PathBuf, u8)> = None;
        let mut send:Option<(String,Vec<PathBuf>)>=None;
        #[cfg(not(target_os="android"))]
        let mut send_to:Option<String>=None;
        let mut close=false;
        ui.spacing_mut().item_spacing=egui::vec2(6.0,4.0);ui.spacing_mut().interact_size.y=26.0;
        let mut scope=self.gallery_peer.clone();
        let title=scope.as_ref().and_then(|id|self.chats.get(id)).map(|c|c.peer.who.name.clone()).unwrap_or("Все устройства".into());
        ui.horizontal_wrapped(|ui|{
            if chat_ui::icon(ui,"back",true).on_hover_text("Назад").clicked(){close=true;}
            ui.label(RichText::new("Файлы").size(18.0).strong());
            egui::ComboBox::from_id_salt("file-scope").selected_text(title).show_ui(ui,|ui|{
                ui.selectable_value(&mut scope,None,"Все устройства");
                let mut peers:Vec<_>=self.chats.iter().collect();peers.sort_by_key(|(_,c)|c.peer.who.name.to_lowercase());
                for (id,c) in peers{ui.selectable_value(&mut scope,Some(id.clone()),&c.peer.who.name);}
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                if chat_ui::mode_icon(ui,"list",!self.gallery_tiles).on_hover_text("Список").clicked(){self.gallery_tiles=false;}
                if chat_ui::mode_icon(ui,"grid",self.gallery_tiles).on_hover_text("Плитка").clicked(){self.gallery_tiles=true;}
                #[cfg(not(target_os="android"))]
                {
                    let plus=chat_ui::mode_icon(ui,"attach",false).on_hover_text("Отправить файлы");
                    let popup=ui.make_persistent_id("gallery-send-target");
                    if plus.clicked(){if let Some(peer)=scope.clone(){send_to=Some(peer);}else{ui.memory_mut(|m|m.toggle_popup(popup));}}
                    egui::popup::popup_below_widget(ui,popup,&plus,egui::popup::PopupCloseBehavior::CloseOnClickOutside,|ui|{
                        ui.set_min_width(190.0);ui.label("Кому отправить?");ui.separator();
                        let mut peers:Vec<_>=self.chats.iter().collect();peers.sort_by_key(|(_,c)|(!online(c),c.peer.who.name.to_lowercase()));
                        if peers.is_empty(){ui.label("Нет устройств");}
                        for (id,c) in peers{if ui.button(&c.peer.who.name).clicked(){send_to=Some(id.clone());ui.memory_mut(|m|m.close_popup());}}
                    });
                }
            });
        });
        if scope!=self.gallery_peer{self.gallery_peer=scope.clone();self.gallery_page=0;self.file_picks.clear();self.file_select_mode=false;self.thumbs.clear();}
        if close{self.gallery=false;self.file_picks.clear();self.file_select_mode=false;if self.gallery_from_home{self.selected=None;}self.thumbs.clear();return;}
        #[cfg(not(target_os="android"))]
        {
            if let Some(peer)=send_to.take(){if let Some(paths)=rfd::FileDialog::new().pick_files(){send=Some((peer,paths));}}
            if field!(self,ui,gallery_search,"Поиск файлов",ui.available_width(),28.0,native_input::Target::GallerySearch).changed(){self.gallery_page=0;}
            let dropped:Vec<_>=ctx.input(|i|i.raw.dropped_files.iter().filter_map(|f|f.path.clone()).collect());
            if !dropped.is_empty(){if let Some(peer)=scope.clone(){send=Some((peer,dropped));}else{self.status="Выберите устройство для отправки файлов".into();}}
        }
        {
            #[cfg(target_os="android")]
            if field!(self,ui,gallery_search,"Поиск файлов",ui.available_width(),34.0,native_input::Target::GallerySearch).changed() { self.gallery_page = 0; }
            ui.horizontal_wrapped(|ui| {
                for (kind, label) in [(None,"Все"),(Some(Kind::Photo),"Фото"),(Some(Kind::Video),"Видео"),(Some(Kind::Audio),"Аудио"),(Some(Kind::File),"Файлы")] {
                    if chat_ui::pill(ui,label,self.gallery_kind==kind).clicked(){self.gallery_kind=kind;self.gallery_page=0;}
                }
            });
            let query = self.gallery_search.trim().to_lowercase();
            let mut rows: Vec<_> = self.chats.iter().filter(|(id,_)|scope.as_ref().map_or(true,|p|p==*id)).flat_map(|(_,c)| c.messages.iter().filter_map(|m| {
                if let Content::File { name, path, len } = &m.content {
                    let kind = Kind::from_name(name);
                    if self.gallery_kind.map_or(true, |v| v == kind) && (query.is_empty() || name.to_lowercase().contains(&query) || c.peer.who.name.to_lowercase().contains(&query)) {
                        return Some((m.time, c.peer.who.name.clone(), name.clone(), path.clone(), *len, kind, m.mine));
                    }
                }
                None
            })).collect();
            let own=self.net.as_ref().map(|n|n.who.id.as_str()).unwrap_or("");
            for g in self.groups.iter().filter(|g|scope.as_ref().map_or(true,|p|p==&g.info.id)) {
                for e in &g.messages {
                    if let Some(Content::File {name,path,len})=&e.file {
                        let kind=Kind::from_name(name);
                        if self.gallery_kind.map_or(true,|v|v==kind) && (query.is_empty() || name.to_lowercase().contains(&query) || g.info.name.to_lowercase().contains(&query)) {
                            rows.push((e.packet.time,g.info.name.clone(),name.clone(),path.clone(),*len,kind,e.sender.id==own));
                        }
                    }
                }
            }
            rows.sort_by(|a,b| b.0.cmp(&a.0));
            let pages = rows.len().div_ceil(12).max(1);
            self.gallery_page = self.gallery_page.min(pages - 1);
            ui.horizontal(|ui|{
                ui.label(RichText::new(format!("Файлов: {}",rows.len())).small().weak());
                if pages>1{if chat_ui::icon(ui,"back",self.gallery_page>0).on_hover_text("Предыдущая страница").clicked(){self.gallery_page-=1;}ui.label(format!("{} / {}",self.gallery_page+1,pages));if chat_ui::icon(ui,"next",self.gallery_page+1<pages).on_hover_text("Следующая страница").clicked(){self.gallery_page+=1;}}
            });
            self.file_picks.retain(|p|rows.iter().any(|r|&r.3==p));
            let mut delete_files=None;
            let start = self.gallery_page * 12;
            let visible = &rows[start.min(rows.len())..(start+12).min(rows.len())];
            self.thumbs.retain(|p,_| visible.iter().any(|r| &r.3 == p));
            let mut clicked_file=false;
            let shown=egui::ScrollArea::vertical().auto_shrink([false,false]).show(ui, |ui| {
                let cols=if self.gallery_tiles{((ui.available_width()/205.0).floor() as usize).clamp(1,5)}else{1};
                let cell=((ui.available_width()-(cols.saturating_sub(1) as f32)*8.0)/cols as f32).max(90.0);
                for chunk in visible.chunks(cols){
                    ui.horizontal_top(|ui|{
                        ui.spacing_mut().item_spacing.x=8.0;
                        for (_,peer,name,path,len,kind,mine) in chunk{
                            ui.allocate_ui_with_layout(egui::vec2(cell,0.0),egui::Layout::top_down(egui::Align::Min),|ui|{
                                ui.set_width(cell);
                                let picked=self.file_picks.contains(path);
                                let card=egui::Frame::new().fill(if self.dark{Color32::from_rgb(62,68,61)}else{Color32::from_rgb(239,241,232)}).inner_margin(12).corner_radius(14).stroke(egui::Stroke::new(1.0,if self.dark{Color32::from_rgb(77,84,75)}else{Color32::from_rgb(218,224,209)})).show(ui,|ui|{
                                    let avail=(cell-28.0).max(60.0);ui.set_width(avail);ui.set_max_width(avail);
                                    let tiles=self.gallery_tiles;
                                    let mut render=|ui:&mut egui::Ui,cache:&mut HashMap<PathBuf,Option<egui::TextureHandle>>,action:&mut Option<(String,PathBuf,u8)>|{
                                        let size=if tiles{egui::vec2(avail,112.0)}else{egui::vec2(68.0,64.0)};
                                        #[cfg(target_os="windows")]
                                        if *kind==Kind::Video{self.inline_cache.show_sized(ui,path,*kind,size,false);return;}
                                        if *kind==Kind::Photo{
                                            let texture=cache.entry(path.clone()).or_insert_with(||media::image(path,160).ok().map(|img|ctx.load_texture(format!("file-thumb-{}",path.display()),egui::ColorImage::from_rgba_unmultiplied([img.width() as usize,img.height() as usize],img.as_raw()),egui::TextureOptions::LINEAR)));
                                            if let Some(t)=texture{let v=t.size_vec2();let factor=(size.x/v.x).min(size.y/v.y);let (rect,_)=ui.allocate_exact_size(size,egui::Sense::hover());ui.painter().image(t.id(),egui::Rect::from_center_size(rect.center(),v*factor),egui::Rect::from_min_max(egui::Pos2::ZERO,egui::pos2(1.0,1.0)),Color32::WHITE);}
                                            else{chat_ui::file_tile(ui,size,name);}
                                        }else{chat_ui::file_tile(ui,size,name);}
                                    };
                                    let details=|ui:&mut egui::Ui,action:&mut Option<(String,PathBuf,u8)>|{
                                        ui.add_sized([ui.available_width(),24.0],egui::Label::new(RichText::new(name).size(15.0).strong()).truncate()).on_hover_text(name);
                                        ui.add(egui::Label::new(RichText::new(format!("{} · {}",format_file_size(*len),if *mine{"Отправлено"}else{"Получено"})).size(13.0).weak()).truncate());
                                        ui.add(egui::Label::new(RichText::new(peer).size(13.0).weak()).truncate());

                                    };
                                    if tiles{render(ui,&mut self.thumbs,&mut action);details(ui,&mut action);}
                                    else{ui.horizontal_top(|ui|{render(ui,&mut self.thumbs,&mut action);let w=ui.available_width().max(40.0);ui.allocate_ui_with_layout(egui::vec2(w,0.0),egui::Layout::top_down(egui::Align::Min),|ui|{ui.set_max_width(w);details(ui,&mut action);});});}
                                });
                                if picked{ui.painter().rect_stroke(card.response.rect.shrink(1.0),13.0,egui::Stroke::new(2.0,accent(self.dark)),egui::StrokeKind::Inside);}
                                let hit=card.response.rect.intersect(ui.clip_rect());
                                let click=ui.interact(hit,egui::Id::new(("file-card",path)),egui::Sense::click());
                                let hold=if self.open_on_click{chat_ui::hold(ui,click.id.with("hold"),hit)}else{chat_ui::Hold::None};
                                if hold==chat_ui::Hold::Start{self.file_select_mode=true;self.file_picks.insert(path.clone());}if hold!=chat_ui::Hold::None{clicked_file=true;}
                                if click.clicked()&&hold==chat_ui::Hold::None{clicked_file=true;if !self.open_on_click||self.file_select_mode{if !(click.double_clicked()&&!self.open_on_click)&&!self.file_picks.remove(path){self.file_picks.insert(path.clone());}}}
                                if click.secondary_clicked(){clicked_file=true;if !self.file_picks.contains(path){self.file_picks.clear();self.file_select_mode=false;self.file_picks.insert(path.clone());}self.file_select_mode=true;}
                                let selected=if self.file_picks.contains(path){self.file_picks.iter().cloned().collect::<Vec<_>>()}else{vec![path.clone()]};
                                let open_action=if *kind==Kind::Photo{0}else if matches!(kind,Kind::Audio|Kind::Video){1}else{4};
                                if hold==chat_ui::Hold::None&&if self.open_on_click{click.clicked()&&!self.file_select_mode}else{click.double_clicked()}{action=Some((name.clone(),path.clone(),open_action));}
                                click.context_menu(|ui|{
                                    if selected.len()==1{
                                        if ui.button("Открыть").clicked(){action=Some((name.clone(),path.clone(),open_action));ui.close_menu();}
                                        if ui.button("Показать в папке").clicked(){action=Some((name.clone(),path.clone(),2));ui.close_menu();}
                                    }
                                    if ui.button("Копировать имена").clicked(){
                                        ctx.copy_text(rows.iter().filter(|row|selected.contains(&row.3)).map(|row|row.2.as_str()).collect::<Vec<_>>().join("\n"));ui.close_menu();
                                    }
                                    ui.separator();
                                    if ui.button("Удалить выбранное…").clicked(){delete_files=Some(LocalAction::Batch(vec![],selected.clone()));ui.close_menu();}
                                });
                            });
                        }
                    });
                }
                if rows.is_empty(){ui.label("Нет файлов");}
            });
            if let Some(action)=delete_files{self.confirm_delete=Some(action);self.file_picks.clear();self.file_select_mode=false;}
            if !clicked_file&&ui.input(|i|i.pointer.button_clicked(egui::PointerButton::Primary)&&i.pointer.interact_pos().is_some_and(|p|shown.inner_rect.contains(p))){self.file_picks.clear();self.file_select_mode=false;}
        }
        if let Some((peer,paths))=send{self.send_files(&peer,paths);}
        if let Some((name,path,what)) = action {
            match what {
                0 => self.preview_image(&ctx, name, path),
                1 => self.play_media(name,path),
                3 => self.confirm_delete=Some(LocalAction::File(path)),
                #[cfg(not(target_os="android"))]
                4=>if let Err(e)=open_media(&path){self.status=e.to_string();},
                _ => {
                    #[cfg(target_os = "android")]
                    self.export_android(&name,&path);
                    #[cfg(not(target_os = "android"))]
                    if let Some(folder) = path.parent() { if let Err(e) = open_folder(folder) { self.status = e.to_string(); } }
                }
            }
        }
    }
    #[cfg(target_os = "windows")]
    fn poll_tray(&mut self, ctx: &egui::Context) {
        if self.tray.is_none()&&windows_tray::take_activation(&self.data){ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));ctx.send_viewport_cmd(egui::ViewportCommand::Focus);}
        if let Some(tray) = &self.tray {
            match tray.poll() {
                Some(windows_tray::Action::Open) => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                Some(windows_tray::Action::Quit) => {
                    self.quitting = true;
                    self.save_settings();
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    return;
                }
                None => {}
            }
            if !self.quitting && self.tray_enabled && ctx.input(|i| i.viewport().close_requested()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            }
        }
    }
    #[cfg(target_os = "android")]
    fn poll_native_text(&mut self) {
        let Some(p)=self.text_pending.as_ref() else{return;};
        let path=native_input::result_path(&self.data,&p.token);
        if !path.exists() {
            if p.started.elapsed()>Duration::from_secs(600){self.text_pending=None;}
            return;
        }
        let p=self.text_pending.take().unwrap();
        let result=storage::load::<native_input::ResultText>(&path);
        let _=std::fs::remove_file(path);
        if let Ok(native_input::ResultText{text:Some(text)})=result {
            use native_input::Target::*;
            match p.target {
                Draft(id) if self.selected.as_ref()==Some(&id)=>self.draft=text,
                GroupDraft(id) if self.group_selected.as_ref()==Some(&id)=>self.group_draft=text,
                Search=>self.search=text,ChatSearch=>self.chat_search=text,GroupName=>self.group_name=text,
                GallerySearch=>{self.gallery_search=text;self.gallery_page=0;},Name=>self.name_edit=text,
                _=>{}
            }
        }
    }
    #[cfg(target_os = "android")]
    fn poll_android_files(&mut self) {
        let Some(p) = self.pending_file.as_ref() else { return; };
        let path = self.data.join("saf-results").join(format!("{}.json", p.token));
        if !path.exists() {
            if p.started.elapsed() > Duration::from_secs(3600) { self.pending_file = None; self.status = "Выбор файла не завершён".into(); }
            return;
        }
        let pending = self.pending_file.take().unwrap();
        let result = storage::load::<android_files::ResultFile>(&path);
        let _ = std::fs::remove_file(path);
        match result {
            Ok(r) if r.error.is_some() => self.status = r.error.unwrap(),
            Ok(r) if r.paths.is_empty() => self.status.clear(),
            Ok(r) => match pending.operation {
                android_files::Operation::Pick(id) => {
                    self.status.clear();
                    if self.selected.as_ref()==Some(&id){
                        if let Some(app)=&self.android_app{
                            if let Err(e)=android_files::stage_files(app,&id,&r.paths){self.status=e;}
                            else{self.composer_reveal=true;}
                        }
                    }else{
                        for p in r.paths{if p.starts_with(self.data.join("imports")){let _=std::fs::remove_file(p);}}
                    }
                }
                android_files::Operation::Voice(id)=>self.send_files(&id,r.paths),
                android_files::Operation::Export => self.status = "Файл сохранён".into(),
            },
            Err(e) => self.status = format!("Файлы: {e}"),
        }
    }
    #[cfg(target_os = "android")]
    fn pick_android(&mut self, peer: String) {
        if self.pending_file.is_some() { self.status = "Дождитесь завершения операции с файлами".into(); return; }
        if let Some(app) = &self.android_app {
            match android_files::pick(app, peer) {
                Ok(p) => { self.pending_file = Some(p); self.status = "Выбор файлов…".into(); }
                Err(e) => self.status = format!("Выбор файлов: {e}"),
            }
        }
    }
    #[cfg(target_os = "android")]
    fn export_android(&mut self, name: &str, path: &std::path::Path) {
        if self.pending_file.is_some() { self.status = "Дождитесь завершения операции с файлами".into(); return; }
        if let Some(app) = &self.android_app {
            match android_files::export(app, name, path) {
                Ok(p) => { self.pending_file = Some(p); self.status = "Сохранение файла…".into(); }
                Err(e) => self.status = format!("Сохранение: {e}"),
            }
        }
    }
    fn conversation(&mut self, ui: &mut egui::Ui, narrow: bool) {
        let Some(id) = self.selected.clone() else { ui.centered_and_justified(|ui| { ui.label("Выберите устройство, чтобы начать общение"); }); return; };
        ui.horizontal(|ui|{
            if narrow&&chat_ui::icon(ui,"back",true).clicked(){self.message_picks.clear();self.message_select_mode=false;self.selected=None;self.chat_menu=false;}
            if let Some(c)=self.chats.get(&id){
                if chat_ui::device_with_kind(ui,self.peer_icon(&id,&c.peer.who.name),38.0).on_hover_text("Изменить иконку устройства").clicked(){self.device_icon_target=Some(id.clone());}
                ui.vertical(|ui|{ui.label(RichText::new(&c.peer.who.name).size(17.0).strong());chat_ui::presence(ui,online(c));});
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                if narrow&&chat_ui::icon(ui,"folder",true).on_hover_text("Файлы чата").clicked(){self.open_gallery(Some(id.clone()),false);}
                let menu=chat_ui::icon(ui,"menu",true).on_hover_text("Действия чата");
                let popup=ui.make_persistent_id("chat-actions");
                if menu.clicked(){ui.memory_mut(|m|m.toggle_popup(popup));}
                egui::popup::popup_below_widget(ui,popup,&menu,egui::popup::PopupCloseBehavior::CloseOnClickOutside,|ui|{
                    ui.set_min_width(180.0);
                    if ui.button("Поиск по чату").clicked(){self.chat_filter_open=!self.chat_filter_open;if !self.chat_filter_open{self.chat_search.clear();}ui.memory_mut(|m|m.close_popup());}
                    let available=self.chats.get(&id).map(online).unwrap_or(false)&&self.net.is_some()&&!self.speed_testing;
                    if ui.add_enabled(available,egui::Button::new("Тест скорости")).clicked(){
                        if let (Some(net),Some(c))=(&self.net,self.chats.get(&id)){self.speed_testing=true;self.speed_result="Измерение…".into();net.speed_test(c.peer.clone());}ui.memory_mut(|m|m.close_popup());
                    }
                    ui.separator();
                    if ui.button("Удалить чат…").clicked(){self.confirm_delete=Some(LocalAction::Chat(id.clone()));ui.memory_mut(|m|m.close_popup());}
                });
            });
        });
        ui.add_space(6.0);
        if self.selected.is_none(){return;}
        if !self.speed_result.is_empty(){ui.horizontal(|ui|{ui.label(&self.speed_result);if ui.small_button("×").clicked(){self.speed_result.clear();}});}
        if self.chat_filter_open{
            field!(self,ui,chat_search,"Поиск по чату",ui.available_width(),32.0,native_input::Target::ChatSearch);
        }
        if self.show_files{if ui.button("Показать все сообщения").clicked(){self.show_files=false;}}
        #[cfg(not(target_os="android"))]
        self.message_picks.retain(|(peer,i,key)|peer==&id&&self.chats.get(peer).and_then(|c|c.messages.get(*i)).is_some_and(|m|message_stamp(m)==*key));
        let mut delete_request:Option<LocalAction>=None;
        let filter = self.chat_search.trim().to_lowercase();
        let progress_space=if self.progress.contains_key(&id){24.0}else{0.0};
        #[cfg(target_os="android")]
        let room=(ui.available_height()-progress_space-2.0).max(1.0);
        #[cfg(not(target_os="android"))]
        let room=(ui.available_height()-56.0-progress_space).max(1.0);
        let chat_width=(ui.available_width()-4.0).max(1.0);
        #[cfg(target_os="android")]
        let reveal=std::mem::take(&mut self.composer_reveal);
        let mut preview_request:Option<(String,PathBuf)> = None;
        let mut play_request:Option<(String,PathBuf)> = None;
        let mut file_request:Option<(String,PathBuf)>=None;
        let mut retry_file:Option<String> = None;
        #[cfg(not(target_os="android"))]
        let mut clicked_message=false;
        #[cfg(target_os="android")]
        let mut selection=self.inline_selection.take().filter(|(peer,_)|peer==&id).map(|(_,s)|s);
        #[cfg(target_os="android")]
        if let Some(s)=&selection{if self.chats.get(&id).and_then(|c|c.messages.get(s.message)).map_or(true,|m|!matches!(&m.content,Content::Text(t) if t==&s.text)){selection=None;}}
        let scroll=egui::ScrollArea::vertical().id_salt(("bounded-chat-v3",&id)).max_height(room).min_scrolled_height(0.0).auto_shrink([false,false]).stick_to_bottom(true);
        #[cfg(not(target_os="android"))]
        let scroll=scroll.drag_to_scroll(false);
        #[cfg(target_os="android")]
        let motion_id=egui::Id::new(("chat-kinetic-v3",&id));
        #[cfg(target_os="android")]
        let (motion,forced)=chat_ui::Kinetic::prepare(ui,motion_id,reveal||selection.is_some());
        #[cfg(target_os="android")]
        let scroll=if selection.is_some(){scroll.drag_to_scroll(false).stick_to_bottom(false)}else if let Some(offset)=forced{scroll.drag_to_scroll(false).stick_to_bottom(false).vertical_scroll_offset(offset)}else{scroll.drag_to_scroll(false)};
        let shown=scroll.show(ui, |ui| {
            let row_width=ui.available_width().min(chat_width).min(ui.clip_rect().right()-ui.max_rect().left()-4.0).max(1.0);
            ui.set_width(row_width);
            if let Some(c)=self.chats.get(&id){
                if c.messages.is_empty(){ui.label(RichText::new("Начните диалог").weak());}
                for (index,message) in c.messages.iter().enumerate(){
                    if self.show_files&&!matches!(&message.content,Content::File{..}){continue;}
                    if !filter.is_empty()&&!message.summary().to_lowercase().contains(&filter){continue;}
                    let mine=message.mine;
                    let media=matches!(&message.content,Content::File{name,..} if matches!(Kind::from_name(name),Kind::Photo|Kind::Video));
                    let padding=if media{0.0}else{7.0};
                    let max=(row_width*0.78).min(420.0).max(1.0);
                    let inner_max=(max-padding*2.0).max(1.0);
                    let pick=(id.clone(),index,message_stamp(message));let chosen=self.message_picks.contains(&pick);
                    let fill=if chosen{if self.dark{Color32::from_rgb(65,100,74)}else{Color32::from_rgb(204,230,174)}}else if mine{chat_ui::outgoing(self.dark)}else if self.dark{Color32::from_rgb(82,88,81)}else{Color32::from_rgb(238,232,220)};
                    let ink=if media{if self.dark{Color32::from_rgb(222,222,225)}else{Color32::from_rgb(75,75,78)}}else if mine{chat_ui::outgoing_ink(self.dark)}else if self.dark{Color32::from_rgb(237,240,245)}else{Color32::from_rgb(28,34,43)};
                    let time=chat_ui::time_label(message.time);
                    let time_width=ui.painter().layout_no_wrap(time.clone(),egui::FontId::proportional(10.0),ink).size().x+if mine{22.0}else{0.0};
                    let (content_width,one_line)=match &message.content{
                        Content::Text(text)=>{
                            let width=ui.painter().layout_no_wrap(text.clone(),egui::FontId::proportional(17.0),ink).size().x;
                            let inline=!text.contains('\n')&&width+time_width+8.0<=inner_max;
                            (if inline{width+time_width+8.0}else{inner_max},inline)
                        },
                        Content::File{name,path,..} if media=>(self.inline_cache.dimensions(path,inner_max).x.min(inner_max).max(time_width.min(inner_max)),false),
                        Content::File{name,..}=>{
                            let w=ui.painter().layout_no_wrap(name.clone(),egui::FontId::proportional(13.0),ink).size().x;
                            (w.max(136.0).min(inner_max),false)
                        }
                    };
                    let content_width=content_width.max(1.0);
                    let outer=(content_width+padding*2.0).min(row_width);
                    let row_start=ui.cursor().min;
                    let x=if mine{row_start.x+(row_width-outer).max(0.0)}else{row_start.x};
                    let rect=egui::Rect::from_min_size(egui::pos2(x,row_start.y),egui::vec2(outer,0.0));
                    let mut row_ui=ui.new_child(egui::UiBuilder::new().id_salt(("bubble-v3",index)).max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                    row_ui.set_clip_rect(ui.clip_rect());
                    let row_height={
                        let ui=&mut row_ui;
                        #[cfg(target_os="android")]
                        let mut text_layout:Option<(std::sync::Arc<egui::Galley>,egui::Pos2)>=None;
                        #[cfg(not(target_os="android"))]
                        let mut text_response:Option<egui::Response>=None;
                        let card=egui::Frame::new().fill(if media&&!chosen{Color32::TRANSPARENT}else{fill}).corner_radius(12).inner_margin(if media{0}else{7}).show(ui,|ui|{
                            ui.set_width(content_width);
                            ui.set_max_width(content_width);
                            ui.spacing_mut().item_spacing=egui::vec2(4.0,2.0);
                            ui.visuals_mut().override_text_color=Some(ink);
                            let time_row=|ui:&mut egui::Ui|{
                                ui.label(RichText::new(&time).size(10.0).color(ink));
                                if mine{chat_ui::delivery(ui,message.pending,ink);}
                            };
                            let mut media_clicked=(false,false,None);
                            match &message.content{
                                Content::Text(text)=>{
                                    let mut job=egui::text::LayoutJob::simple(text.clone(),egui::FontId::proportional(17.0),ink,content_width);
                                    job.wrap.break_anywhere=true;
                                    let galley=ui.painter().layout_job(job);
                                    if one_line{
                                        ui.horizontal(|ui|{
                                            let response=ui.add(egui::Label::new(galley.clone()).selectable(!cfg!(target_os="android")));
                                            #[cfg(not(target_os="android"))]
                                            {text_response=Some(response.clone());}
                                            #[cfg(target_os="android")]
                                            {text_layout=Some((galley,response.rect.min));}
                                            time_row(ui);
                                        });
                                    }else{
                                        let response=ui.add(egui::Label::new(galley.clone()).selectable(!cfg!(target_os="android")));
                                            #[cfg(not(target_os="android"))]
                                            {text_response=Some(response.clone());}
                                            #[cfg(target_os="android")]
                                            {text_layout=Some((galley,response.rect.min));}
                                    }
                                },
                                Content::File{name,path,len}=>{
                                    let kind=Kind::from_name(name);
                                    media_clicked=self.inline_cache.show(ui,path,kind,
                                        #[cfg(target_os="android")] self.android_app.as_ref(),
                                        #[cfg(target_os="android")] &self.data);
                                    if !media{
                                        ui.add(egui::Label::new(RichText::new(name).color(ink).size(13.0)).wrap());
                                        ui.label(RichText::new(format!("{:.2} МБ · {}",*len as f64/1e6,kind.label())).size(11.0).color(ink));
                                    }
                                    if mine&&message.pending{
                                        if let Some(error)=&message.file_error{
                                            ui.add(egui::Label::new(RichText::new(error).small()).wrap());
                                        }else if let Some(mid)=&message.id{
                                            if let Some((done,total,mbps))=self.file_progress.get(&(id.clone(),mid.clone())){
                                                ui.add(egui::ProgressBar::new(if *total==0{1.0}else{*done as f32 / *total as f32}).desired_width(content_width).text(format!("{:.1} Мбит/с",mbps)));
                                            }
                                        }
                                    }
                                }
                            }
                            if !one_line{
                                ui.horizontal(|ui|{ui.add_space((content_width-time_width-4.0).max(0.0));time_row(ui);});
                            }
                            media_clicked
                        });
                        if chosen{ui.painter().rect_stroke(card.response.rect.shrink(0.75),12.0,egui::Stroke::new(1.5,accent(self.dark)),egui::StrokeKind::Inside);}
                        let bubble_rect=card.response.rect.intersect(ui.clip_rect());
                        #[cfg(not(target_os="android"))]
                        let click=chat_ui::message_response(ui,egui::Id::new(("message-v2",&id,index)),bubble_rect,text_response.as_ref());
                        #[cfg(target_os="android")]
                        let click=ui.interact(bubble_rect,egui::Id::new(("message-v2",&id,index)),egui::Sense::click());
                        #[cfg(not(target_os="android"))]
                        {
                            let child=text_response.as_ref().or(card.inner.2.as_ref());
                            let hold=if self.open_on_click{chat_ui::hold(ui,click.id.with("hold"),bubble_rect)}else{chat_ui::Hold::None};
                            let target=child.filter(|r|r.secondary_clicked()||r.context_menu_opened()).unwrap_or(&click);
                            let right=target.secondary_clicked();
                            if right{clicked_message=true;if !self.message_picks.contains(&pick){self.message_picks.clear();self.message_select_mode=false;self.message_picks.insert(pick.clone());}self.message_select_mode=true;}
                            let tapped=!ui.input(|i|i.pointer.is_decidedly_dragging())&&(click.clicked()||child.is_some_and(|r|r.clicked())||ui.input(|i|i.pointer.button_clicked(egui::PointerButton::Primary)&&i.pointer.interact_pos().is_some_and(|p|bubble_rect.contains(p))));
                            let double=click.double_clicked()||child.is_some_and(|r|r.double_clicked());
                            if hold==chat_ui::Hold::Start{self.message_select_mode=true;self.message_picks.insert(pick.clone());clicked_message=true;}
                            if hold!=chat_ui::Hold::None{clicked_message=true;}
                            if tapped&&!right&&hold==chat_ui::Hold::None{clicked_message=true;if !self.open_on_click||self.message_select_mode{if !(double&&!self.open_on_click)&&!self.message_picks.remove(&pick){self.message_picks.insert(pick.clone());}}}
                            let open_now=hold==chat_ui::Hold::None&&!right&&if self.open_on_click{tapped&&!self.message_select_mode}else{double};
                            let selected=if self.message_picks.contains(&pick){self.message_picks.iter().cloned().collect::<Vec<_>>()}else{vec![pick.clone()]};
                            if open_now{
                                if let Content::File{name,path,..}=&message.content{file_request=Some((name.clone(),path.clone()));}
                            }
                            target.context_menu(|ui|{
                                if ui.button(if selected.len()>1{"Копировать выбранное"}else if matches!(&message.content,Content::Text(_)){"Копировать текст"}else{"Копировать имя файла"}).clicked(){
                                    let text=selected.iter().filter_map(|(peer,i,key)|self.chats.get(peer).and_then(|c|c.messages.get(*i)).filter(|m|message_stamp(m)==*key).map(|m|m.summary())).collect::<Vec<_>>().join("\n");
                                    ui.ctx().copy_text(text);ui.close_menu();
                                }
                                if selected.len()==1{
                                    if let Content::File{name,path,..}=&message.content{
                                        if ui.button("Открыть файл").clicked(){file_request=Some((name.clone(),path.clone()));ui.close_menu();}
                                        if ui.button("Показать в папке").clicked(){if let Some(folder)=path.parent(){if let Err(e)=open_folder(folder){self.status=e.to_string();}}ui.close_menu();}
                                        if message.file_error.is_some()&&ui.button("Повторить отправку").clicked(){retry_file=message.id.clone();ui.close_menu();}
                                    }
                                }
                                ui.separator();
                                if ui.button(if selected.len()>1{"Удалить выбранное…"}else{"Удалить сообщение…"}).clicked(){delete_request=Some(LocalAction::Batch(selected.clone(),vec![]));ui.close_menu();}
                            });
                        }
                        #[cfg(target_os="android")]
                        if click.secondary_clicked()||card.inner.1{
                            #[cfg(target_os="android")]
                            if let (Content::Text(text),Some((galley,origin)))=(&message.content,&text_layout){
                                let pos=ui.input(|i|i.pointer.interact_pos()).unwrap_or(*origin);
                                let at=galley.cursor_from_pos(pos-*origin).ccursor.index;
                                selection=Some(chat_ui::InlineSelection::word(text,index,at));
                            }
                            else{self.context_target=Some(ContextTarget::Message(id.clone(),index));}
                            #[cfg(not(target_os="android"))]
                            {self.context_target=Some(ContextTarget::Message(id.clone(),index));}
                        }else if click.clicked()||card.inner.0{
                            if let Content::File{name,path,..}=&message.content{
                                let kind=Kind::from_name(name);
                                if message.file_error.is_some(){retry_file=message.id.clone();}
                                else if kind==Kind::Photo{preview_request=Some((name.clone(),path.clone()));}
                                else if matches!(kind,Kind::Video|Kind::Audio){play_request=Some((name.clone(),path.clone()));}
                                else{file_request=Some((name.clone(),path.clone()));}
                            }else if cfg!(target_os="android"){
                                #[cfg(target_os="android")]
                                if selection.is_some(){selection=None;}else{self.context_target=Some(ContextTarget::Message(id.clone(),index));}
                            }
                        }
                        #[cfg(target_os="android")]
                        if let (Some(s),Some((galley,origin)))=(&mut selection,&text_layout){if s.message==index{s.paint(ui,galley,*origin);}}
                        card.response.rect.height()
                    };
                    ui.advance_cursor_after_rect(egui::Rect::from_min_size(row_start,egui::vec2(row_width,row_height)));
                    ui.add_space(2.0);
                }
            }
            #[cfg(target_os="android")]
            if reveal{ui.scroll_to_cursor(Some(egui::Align::BOTTOM));}
        });
        #[cfg(target_os="android")]
        {
            motion.finish(ui.ctx(),motion_id,shown.inner_rect,shown.content_size.y,shown.state.offset.y);
            let view=shown.inner_rect;let screen=ui.ctx().screen_rect();
            let right=(view.right()-screen.left()).round() as i32;
            let width=screen.width().round() as i32;
            let bottom=view.bottom().round() as i32;
            let composer=self.composer_y.unwrap_or(-1.0).round() as i32;
            let record=(right,width,bottom,composer,self.composer_ime);
            let key=egui::Id::new("chat-layout-diagnostic");
            if ui.ctx().data(|d|d.get_temp::<(i32,i32,i32,i32,bool)>(key))!=Some(record){
                ui.ctx().data_mut(|d|d.insert_temp(key,record));
                android_log(&format!("Chat bounds right={right} width={width} bottom={bottom} composer={composer} ime={}",if self.composer_ime{1}else{0}));
            }
        }
        #[cfg(not(target_os="android"))]
        if !clicked_message&&ui.input(|i|i.pointer.button_clicked(egui::PointerButton::Primary)&&i.pointer.interact_pos().is_some_and(|p|shown.inner_rect.contains(p))){self.message_picks.clear();self.message_select_mode=false;}
        #[cfg(target_os="android")]
        {
            if let Some(s)=&mut selection{
                let mut copy=None;let mut close=false;let mut delete=false;
                if let Some(anchor)=s.anchor{
                    let screen=ui.ctx().screen_rect();
                    let pos=egui::pos2((anchor.x-110.0).clamp(screen.left()+4.0,(screen.right()-224.0).max(screen.left()+4.0)),(anchor.y-45.0).max(shown.inner_rect.top()+2.0));
                    egui::Area::new(egui::Id::new("inline-select-menu")).order(egui::Order::Foreground).fixed_pos(pos).show(ui.ctx(),|ui|{
                        egui::Frame::popup(ui.style()).show(ui,|ui|{
                            ui.horizontal(|ui|{
                                if ui.button("Копировать").clicked(){copy=Some(s.selected_text());close=true;}
                                if ui.button("Всё").clicked(){s.start=0;s.end=s.text.chars().count();}
                                if ui.button("⋮").clicked(){delete=true;close=true;}
                                if ui.button("×").clicked(){close=true;}
                            });
                        });
                    });
                }
                if let Some(text)=copy{self.copy_local(ui.ctx(),&text);}
                if delete{self.context_target=Some(ContextTarget::Message(id.clone(),s.message));}
                if close{selection=None;}
            }
            self.inline_selection=selection.map(|s|(id.clone(),s));
        }
        if let Some(action)=delete_request{self.confirm_delete=Some(action);self.message_picks.clear();self.message_select_mode=false;}
        if let Some(mid)=retry_file {
            if let Some(m)=self.chats.get_mut(&id).and_then(|c|c.messages.iter_mut().find(|m|m.id.as_deref()==Some(mid.as_str()))) {m.file_error=None;}
            self.save_history();
        }
        if let Some((name, path)) = preview_request {
            #[cfg(target_os="android")]
            if let Some(app)=&self.android_app{
                if let Err(e)=android_files::open_photo(app,&name,&path){self.status=e;}
            }
            #[cfg(not(target_os="android"))]
            if let Err(e)=open_media(&path){self.status=e.to_string();}
        }
        if let Some((name,path))=file_request{
            #[cfg(target_os="android")]
            self.export_android(&name,&path);
            #[cfg(not(target_os="android"))]
            if let Err(e)=open_media(&path){self.status=e.to_string();}
        }
        if let Some((name, path)) = play_request { self.play_media(name,path); }
        #[cfg(not(target_os = "android"))]
        {
            let paths: Vec<_> = ui.ctx().input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
            if !paths.is_empty() { self.send_files(&id, paths); }
        }
        let connected = self.chats.get(&id).map(online).unwrap_or(false);

        if let Some((done, total, mbps)) = self.progress.get(&id) {
            ui.add(egui::ProgressBar::new(if *total == 0 { 1.0 } else { *done as f32 / *total as f32 }).text(format!("{:.1} Мбит/с", mbps)));
        }
        #[cfg(not(target_os="android"))]
        ui.horizontal(|ui|{
            if chat_ui::icon(ui,"plus",true).clicked(){
                if let Some(paths)=rfd::FileDialog::new().pick_files(){self.send_files(&id,paths);}
            }
            let width=(ui.available_width()-if cfg!(target_os="windows"){100.0}else{52.0}).max(35.0);
            let input=ui.add_sized([width,42.0],egui::TextEdit::singleline(&mut self.draft).hint_text("Сообщение").margin(egui::vec2(12.0,10.0)));
            #[cfg(target_os="windows")]
            let mic=chat_ui::icon(ui,"mic",self.net.is_some()).on_hover_text(if connected{"Голосовое сообщение"}else{"Голосовое сообщение · отправится при подключении"});
            if mic.clicked(){self.voice(id.clone());}
            let enter=input.lost_focus()&&ui.input(|i|i.key_pressed(egui::Key::Enter));
            if (chat_ui::icon(ui,"send",true).clicked()||enter)&&!self.draft.trim().is_empty(){
                let text=std::mem::take(&mut self.draft);self.queue_text(&id,text);
            }
        });
    }
}
impl eframe::App for Easy {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.poll(ctx);
        #[cfg(target_os = "windows")]
        {self.poll_tray(ctx);if self.quitting{return;}}
        #[cfg(not(target_os="android"))]
        if ctx.theme()!=(if self.dark{egui::Theme::Dark}else{egui::Theme::Light}){apply_theme(ctx,self.dark);}
        #[cfg(target_os = "android")]
        self.poll_android_files();
        #[cfg(target_os="android")]
        self.poll_native_text();
        self.inline_cache.poll(ctx);
        #[cfg(target_os="android")]
        ctx.data_mut(|d|d.insert_temp(egui::Id::new("easy-kinetic-active"),false));
        #[cfg(target_os="android")]
        {
            self.composer_rect=None;
            if let Some(app)=&self.android_app{
                if let Ok(state)=android_files::composer_read(app){
                    self.composer_bottom=state.bottom;
                    self.composer_top=state.top;self.composer_surface_height=state.height;
                    let viewport=ctx.screen_rect();
                    let width=if state.display_width>0{state.display_width}else{state.surface_width};
                    let scale=if width>0{width as f32/viewport.width().max(1.0)}else{ctx.pixels_per_point().max(0.1)};
                    let origin=if state.display_height>0&&(viewport.height()*scale-state.display_height as f32).abs()<16.0{0.0}
                        else if (viewport.height()*scale-state.height as f32).abs()<16.0{state.surface_y.max(0) as f32}else{0.0};
                    if state.composer_height>0 {self.composer_height=(state.composer_height as f32/scale).max(32.0);}
                    self.composer_y=state.composer_y.filter(|y|*y>=0&&state.open).map(|y|((y as f32-origin)/scale).clamp(0.0,viewport.height()));
                    if state.ime!=self.composer_ime{self.composer_reveal=true;}
                    self.composer_ime=state.ime;
                    self.composer_open=state.open;self.composer_staged=state.staged;
                    let pick=state.pick&&self.selected.as_ref()==Some(&state.key);
                    let voice=state.voice&&self.selected.as_ref()==Some(&state.key);
                    if self.selected.as_ref()==Some(&state.key){
                        self.draft=state.text;
                        if state.send{
                            self.composer_reveal=true;
                            let text=std::mem::take(&mut self.draft);
                            let _=android_files::composer_clear(app,&state.key,&text);
                            if !text.trim().is_empty(){self.queue_text(&state.key,text);}
                            if !state.attachments.is_empty(){self.send_files(&state.key,state.attachments);}
                        }
                    }
                    if pick{self.pick_android(state.key.clone());}
                    if voice{self.voice(state.key);}

                }
            }
        }
        #[cfg(target_os = "android")]
        if !self.background_initialized {
            self.background_initialized = true;
            if self.background { if let Some(app) = &self.android_app { if let Err(e) = android_files::background(app,true) { self.status = e; self.background = false; } } }
        }
        #[cfg(target_os="android")]
        ctx.request_repaint_after(Duration::from_millis(if self.composer_open {100}else{250}));
        #[cfg(not(target_os="android"))]
        ctx.request_repaint_after(Duration::from_millis(250));
        let mut safe = ctx.screen_rect();
        #[cfg(target_os = "android")]
        {
            // Single content boundary, in egui points. The composer is an independent
            // Android popup; its top, rather than a second keyboard-height subtraction,
            // defines the bottom of the message viewport.
            let scale=ctx.pixels_per_point().max(0.1);
            let top=(self.composer_top as f32/scale).max(24.0).min(64.0);
            let nav=(self.composer_bottom as f32/scale).max(24.0);
            let chat=self.selected.is_some();
            let bottom=chat_bottom_inset(safe.height(),top,nav,self.composer_height,self.composer_y,chat);
            let frame=egui::Frame::new().fill(ctx.style().visuals.panel_fill);
            egui::TopBottomPanel::top("android_status_inset_v2").show_separator_line(false).exact_height(top).frame(frame).show(ctx,|_|{});
            // Only the explicit content rectangle below reserves the IME area.
            if chat{
                let y=safe.max.y-bottom;
                self.composer_rect=Some(egui::Rect::from_min_size(egui::pos2(safe.min.x,y),egui::vec2(safe.width(),self.composer_height)));
            }
            safe.min.y+=top;
            safe.max.y-=bottom;
        }
        let narrow = safe.width() < 620.0;
        if self.settings && !cfg!(target_os="android") {
            egui::TopBottomPanel::top("top").show_separator_line(false).show(ctx,|ui|{
                ui.horizontal(|ui|{
                    if let Some(t)=&self.logo{ui.image((t.id(),egui::vec2(34.0,34.0)));}
                    ui.heading(RichText::new("Дружок").color(accent(self.dark)).size(25.0).strong());
                    ui.separator();
                    ui.heading("Настройки");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                        if ui.button("← Назад").clicked(){self.settings=false;}
                    });
                });
            });
        } else if !narrow||self.selected.is_none(){
            egui::TopBottomPanel::top("top").show_separator_line(false).show(ctx,|ui|{
                ui.horizontal(|ui|{
                    if let Some(t)=&self.logo{ui.image((t.id(),egui::vec2(34.0,34.0)));}
                    ui.heading(RichText::new("Дружок").color(accent(self.dark)).size(25.0).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                        if chat_ui::icon(ui,"settings",true).on_hover_text("Настройки").clicked(){self.settings=!self.settings;}
                        if !self.gallery&&chat_ui::icon(ui,"folder",true).on_hover_text("Все файлы").clicked(){self.open_gallery(None,true);}
                        if !self.gallery&&chat_ui::icon(ui,"search",true).on_hover_text("Поиск устройств").clicked(){self.search_open=!self.search_open;if !self.search_open{self.search.clear();}}
                    });
                });
            });
        }
        if !self.status.is_empty() && !self.status.starts_with("Выбрано файлов:") { egui::TopBottomPanel::top("status").show_separator_line(false).show(ctx, |ui| {
            ui.horizontal(|ui| { if ui.button("×").clicked() { self.status.clear(); } ui.label(&self.status); });
        }); }
        if !narrow && !(self.settings && !cfg!(target_os="android")) {
            #[cfg(target_os="android")]
            egui::SidePanel::left("devices").default_width(300.0).min_width(210.0).show(ctx, |ui| self.list(ui));
            #[cfg(not(target_os="android"))]
            {
                let panel=bounded_device_panel(ctx,self.device_sidebar_width,|ui|self.list(ui));
                // The divider is a separate explicit interaction, never derived from content width.
                let edge=panel.response.rect.right();
                let grab=egui::Rect::from_x_y_ranges((edge-4.0)..=(edge+4.0),panel.response.rect.y_range());
                let layer=egui::LayerId::new(egui::Order::Foreground,egui::Id::new("devices-divider-layer"));
                let mut divider=egui::Ui::new(ctx.clone(),egui::Id::new("devices-divider-ui"),egui::UiBuilder::new().layer_id(layer).max_rect(grab));
                let drag=divider.interact(grab,egui::Id::new("devices-divider"),egui::Sense::drag());
                if drag.hovered()||drag.dragged(){ctx.set_cursor_icon(egui::CursorIcon::ResizeHorizontal);}
                if drag.dragged(){if let Some(pos)=drag.interact_pointer_pos(){self.device_sidebar_width=device_panel_width(safe.width(),pos.x-safe.left());ctx.request_repaint();}}
            }
        }
        egui::CentralPanel::default().show(ctx, |ui| {
            #[cfg(not(target_os="android"))]
            if self.settings {
                self.settings_page(ui,ctx);
            } else {
                if self.gallery{self.gallery_ui(ui);}else if narrow && self.selected.is_none(){self.list(ui);}else{self.conversation(ui,narrow);}
            }
            #[cfg(target_os="android")]
            {
                let mut rect=ui.available_rect_before_wrap().intersect(safe);
                rect.max.y=(safe.max.y-2.0).max(rect.min.y+1.0);
                rect.max.x=(rect.max.x-2.0).max(rect.min.x+1.0);
                let mut child=ui.new_child(egui::UiBuilder::new().id_salt("physical-content-v3").max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                child.set_clip_rect(rect);child.set_width(rect.width());
                if narrow&&self.selected.is_none(){self.list(&mut child);}else{self.conversation(&mut child,narrow);}
            }
        });
        // Group protocol, history and UI methods retained; group navigation hidden.
        // The desktop file manager is a primary screen, not an overlapping dialog.
        #[cfg(target_os = "windows")]
        {
            if let Some(r) = &self.recorder {
                let elapsed = r.started.elapsed().as_secs();
                let mut action = if elapsed >= 300 { 1 } else { 0 };
                egui::Window::new("Голосовое сообщение").order(egui::Order::Foreground).interactable(true).constrain_to(safe).collapsible(false).show(ctx, |ui| {
                    ui.label(format!("Запись · {}:{:02}", elapsed/60, elapsed%60));
                    ui.horizontal(|ui| {
                        if ui.button("Отправить").clicked() { action = 1; }
                        if ui.button("Отмена").clicked() { action = 2; }
                    });
                });
                if action != 0 {
                    if let Some(r) = self.recorder.take() {
                        if action == 1 { match r.finish() { Ok((id,path)) => self.send_files(&id,vec![path]), Err(e) => self.status = e } }
                    }
                }
            }
            if let Some(p) = &mut self.player {
                let mut open = true;
                egui::Window::new("Аудиоплеер").order(egui::Order::Foreground).interactable(true).constrain_to(safe).open(&mut open).show(ctx, |ui| {
                    ui.label(&p.name);
                    ui.horizontal(|ui| {
                        if ui.button(if p.paused {"Играть"} else {"Пауза"}).clicked() { if let Err(e) = p.toggle() { self.status = e; } }
                        if ui.button("С начала").clicked() { if let Err(e) = p.restart() { self.status = e; } }
                    });
                });
                if !open { self.player = None; }
            }
        }
        #[cfg(target_os="android")]
        if self.settings {
            egui::Area::new(egui::Id::new("settings-input-shield"))
                .order(egui::Order::Middle).fixed_pos(safe.min).movable(false).interactable(true)
                .show(ctx,|ui|{ui.allocate_exact_size(safe.size(),egui::Sense::click_and_drag());});
            let mut open = true;
            egui::Window::new("Настройки").order(egui::Order::Foreground).interactable(true).constrain_to(safe).open(&mut open).collapsible(false)
                .resizable(true).default_width((safe.width()-32.0).clamp(240.0,440.0))
                .show(ctx, |ui| {
                egui::ScrollArea::vertical().max_height((safe.height()-90.0).max(60.0)).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y=15.0;
                ui.spacing_mut().interact_size.y=34.0;
                ui.spacing_mut().button_padding=egui::vec2(12.0,8.0);
                ui.spacing_mut().icon_width=22.0;
                ui.spacing_mut().icon_spacing=10.0;
                for (kind,font) in &mut ui.style_mut().text_styles {font.size=match kind {egui::TextStyle::Heading=>22.0,egui::TextStyle::Small=>14.0,_=>17.0};}
                ui.label(RichText::new("Тема").size(21.0).strong());
                let old=self.dark;
                ui.horizontal(|ui|{
                    ui.selectable_value(&mut self.dark,false,"Светлая");
                    ui.selectable_value(&mut self.dark,true,"Тёмная");
                });
                if old!=self.dark {apply_theme(ctx,self.dark);}
                ui.separator();
                ui.label(RichText::new("Устройство").size(21.0).strong());
                ui.label("Имя устройства");
                field!(self,ui,name_edit,"Имя устройства",ui.available_width(),34.0,native_input::Target::Name);
                if ui.button("Сохранить имя").clicked() {
                    if let Some(n) = &mut self.net {
                        if let Err(e) = n.rename(&self.data, &self.name_edit) { self.status = e.to_string(); }
                        else { self.name_edit = n.who.name.clone(); }
                    }
                }
                ui.separator();
                ui.label(RichText::new("Сообщения и файлы").size(21.0).strong());
                #[cfg(target_os = "android")]
                if ui.checkbox(&mut self.background, "Работа в фоне").changed() {
                    if let Some(app) = &self.android_app {
                        if let Err(e) = android_files::background(app, self.background) { self.status = e; self.background = false; }
                    }
                }
                #[cfg(target_os = "android")]
                ui.label(RichText::new("Фоновая работа до закрытия приложения; Android может остановить процесс.").weak().small());
                if ui.checkbox(&mut self.open_on_click,"Открывать файлы нажатием").changed(){self.message_picks.clear();self.message_select_mode=false;self.file_picks.clear();self.file_select_mode=false;self.message_select_mode=false;self.file_select_mode=false;}
                if ui.checkbox(&mut self.auto_accept, "Автоматически принимать файлы").changed() {
                    if let Some(n) = &self.net { n.set_auto_accept(self.auto_accept); }
                }
                #[cfg(target_os = "windows")]
                {
                    ui.checkbox(&mut self.notifications,"Уведомления");
                    ui.add_enabled(self.tray.is_some(), egui::Checkbox::new(&mut self.tray_enabled, "Работа в фоне"));
                    let mut desired = self.autostart;
                    if ui.checkbox(&mut desired, "Запускать вместе с Windows").changed() {
                        match windows_tray::autostart(desired) {
                            Ok(()) => self.autostart = desired,
                            Err(e) => self.status = format!("Автозапуск: {e}"),
                        }
                    }
                }
                ui.separator();
                ui.label(RichText::new("Скорость").size(21.0).strong());
                ui.label("Исходящая скорость (на файл)");
                ui.selectable_value(&mut self.unlimited, true, "Без ограничений");
                ui.selectable_value(&mut self.unlimited, false, "Ограничить скорость");
                if self.unlimited {
                    ui.label(RichText::new("Максимум возможностей вашей сети").weak());
                } else {
                    ui.add(egui::Slider::new(&mut self.limit, 1..=10000).logarithmic(true).suffix(" Мбит/с"));
                }
                ui.label(RichText::new("Применяется к новым передачам").weak().small());
                #[cfg(not(target_os="android"))]
                {
                    ui.separator();ui.label(RichText::new("Хранилище").size(21.0).strong());
                    ui.label("Папка загрузок");
                    let folder=self.downloads.root(&self.data.join("received"));
                    ui.add(egui::Label::new(RichText::new(folder.display().to_string()).small()).wrap());
                    ui.horizontal_wrapped(|ui|{
                        if ui.button("Выбрать папку…").clicked(){
                            if let Some(path)=rfd::FileDialog::new().set_directory(&folder).pick_folder(){let mut next=self.downloads.clone();next.folder=Some(path);self.change_downloads(next);}
                        }
                        if ui.button("Открыть папку").clicked(){if let Err(e)=std::fs::create_dir_all(&folder).and_then(|_|open_folder(&folder)){self.status=format!("Папка загрузок: {e}");}}
                        if ui.add_enabled(self.downloads.folder.is_some(),egui::Button::new("По умолчанию")).clicked(){let mut next=self.downloads.clone();next.folder=None;self.change_downloads(next);}
                    });
                    let mut per=self.downloads.per_device;
                    if ui.checkbox(&mut per,"Отдельные папки для устройств").changed(){let mut next=self.downloads.clone();next.per_device=per;self.change_downloads(next);}
                    ui.label(RichText::new("Только для новых передач. Старые файлы остаются на месте.").small().weak());
                }
                ui.collapsing("О приложении",|ui|{
                    ui.label(format!("Дружок {}",env!("CARGO_PKG_VERSION")));
                    ui.label(format!("Файлы: {}", self.downloads.root(&self.data.join("received")).display()));
                    #[cfg(not(target_os="android"))]
                    if ui.button("Открыть журнал сети").clicked(){let path=self.data.join("network.log");if !path.exists(){let _=std::fs::write(&path,"");}if let Err(e)=open_media(&path){self.status=e.to_string();}}
                });
                ui.label(RichText::new("Предварительная версия: трафик не зашифрован.").weak().small());
                });
            });
            self.settings = open;
            self.save_settings();
        }
        #[cfg(target_os="android")]
        if let Some(target)=self.context_target.clone(){
            let mut open=true;let mut action=None;let mut copy=None;
            egui::Window::new("Действия").open(&mut open).constrain_to(safe).collapsible(false).resizable(false).show(ctx,|ui|{
                match &target{
                    ContextTarget::Chat(id)=>{
                        if ui.button("Удалить чат").clicked(){action=Some(LocalAction::Chat(id.clone()));}
                    },
                    ContextTarget::Message(id,index)=>{
                        if let Some(m)=self.chats.get(id).and_then(|c|c.messages.get(*index)){
                            match &m.content{
                                Content::Text(text)=>{if ui.button("Копировать текст").clicked(){copy=Some(text.clone());}},
                                Content::File{name,path,..}=>{
                                    if ui.button("Копировать имя файла").clicked(){copy=Some(name.clone());}
                                    if ui.button("Удалить файл").clicked(){action=Some(LocalAction::File(path.clone()));}
                                }
                            }
                            if ui.button("Удалить сообщение").clicked(){action=Some(LocalAction::Message(id.clone(),*index));}
                        }
                    }
                }
            });
            if !open||action.is_some()||copy.is_some(){self.context_target=None;}
            if let Some(text)=copy{self.copy_local(ctx,&text);}
            if let Some(a)=action{self.confirm_delete=Some(a);}
        }
        if let Some(peer)=self.device_icon_target.clone(){
            let mut open=true;let mut change=None;
            egui::Window::new("Иконка устройства").order(egui::Order::Foreground).interactable(true).open(&mut open).constrain_to(safe).collapsible(false).resizable(false).show(ctx,|ui|{
                if let Some(c)=self.chats.get(&peer){ui.label(&c.peer.who.name);}
                if ui.selectable_label(!self.device_icons.contains_key(&peer),"Автоматически").clicked(){change=Some(None);}
                for (kind,name) in [(0,"Телефон"),(1,"Компьютер"),(2,"Планшет"),(3,"Ноутбук")]{
                    ui.horizontal(|ui|{
                        let icon=chat_ui::device_with_kind(ui,kind,32.0);
                        if icon.clicked()||ui.selectable_label(self.device_icons.get(&peer)==Some(&kind),name).clicked(){change=Some(Some(kind));}
                    });
                }
            });
            if let Some(value)=change{self.set_peer_icon(&peer,value);open=false;}
            if !open{self.device_icon_target=None;}
        }
        if let Some(action)=self.confirm_delete.clone(){
            let mut open=true;let mut confirmed=false;let mut cancel=false;
            egui::Window::new("Подтверждение удаления").order(egui::Order::Foreground).interactable(true).open(&mut open).constrain_to(safe).collapsible(false).resizable(false).show(ctx,|ui|{
                ui.label(match &action{
                    LocalAction::Chat(_)=>"Удалить локальную историю чата? Устройство может появиться снова.",
                    LocalAction::Message(..)=>"Удалить сообщение только на этом устройстве?",
                    LocalAction::File(_)=>"Удалить вложение из локальной переписки и хранилища Easy? Оригинал вне Easy останется.",
                    LocalAction::Batch(..)=>"Удалить выбранное на этом устройстве? Оригиналы вне Easy останутся.",
                });
                ui.horizontal(|ui|{if ui.button("Отмена").clicked(){cancel=true;}if ui.button("Удалить").clicked(){confirmed=true;}});
            });
            if !open||confirmed||cancel{self.confirm_delete=None;}
            if confirmed{self.delete_local(action);}
        }
        if let Some((name, texture)) = &self.preview {
            let mut open = true;
            egui::Window::new(name.clone()).order(egui::Order::Foreground).interactable(true).open(&mut open).constrain_to(safe).show(ctx, |ui| {
                let max = egui::vec2((safe.width() - 45.0).max(40.0), (safe.height() - 100.0).max(40.0));
                let size = texture.size_vec2();
                let scale = (max.x / size.x).min(max.y / size.y).min(1.0);
                ui.image((texture.id(), size * scale));
            });
            if !open { self.preview = None; }
        }
        if let Some(o) = self.offers.front() {
            let mut decision = None;
            egui::Window::new("Входящий файл").order(egui::Order::Foreground).interactable(true).constrain_to(safe).collapsible(false).show(ctx, |ui| {
                ui.label(format!("{}: {}", o.peer.who.name, o.name));
                ui.label(format!("{:.2} МБ", o.len as f64 / 1e6));
                ui.horizontal(|ui| { if ui.button("Принять").clicked() { decision = Some(true); } if ui.button("Отклонить").clicked() { decision = Some(false); } });
            });
            if let Some(d) = decision { if let Some(o) = self.offers.pop_front() { let _ = o.reply.try_send(d); } }
        }
        #[cfg(target_os="android")]
        {
            // Explicit cross-thread wake: delayed repaint alone can be coalesced by Android.
            let moving=ctx.data(|d|d.get_temp::<bool>(egui::Id::new("easy-kinetic-active")).unwrap_or(false));
            let delay=self.inline_cache.next_animation_delay().unwrap_or(Duration::from_millis(if self.composer_ime{40}else{100}));
            if moving||self.composer_open||self.inline_cache.next_animation_delay().is_some(){
                let _=self.repaint_timer.try_send(Instant::now()+delay.min(Duration::from_millis(if moving{16}else if self.composer_ime{40}else{100})));
            }
        }
        #[cfg(target_os="android")]
        if let Some(app)=&self.android_app{
            let enabled=!self.settings&&!self.gallery&&self.context_target.is_none()&&self.confirm_delete.is_none()&&self.preview.is_none()&&self.offers.is_empty()&&self.pending_file.is_none()&&self.text_pending.is_none();
            let (key,geometry)=if enabled{
                if let (Some(id),Some(r))=(&self.selected,self.composer_rect){
                    let k=ctx.pixels_per_point();(id.clone(),format!("{},{},{},{}",(r.min.x*k).round() as i32,(r.min.y*k).round() as i32,(r.width()*k).round() as i32,(r.height()*k).round() as i32))
                }else{(String::new(),String::new())}
            }else{(String::new(),String::new())};
            let signature=format!("{key}|{geometry}|{}",self.dark);
            if signature!=self.composer_geometry||(!key.is_empty()&&!self.composer_open){
                if android_files::composer(app,&key,&self.draft,&geometry,self.dark).is_ok(){self.composer_geometry=signature;}
            }
        }
    }
}
#[cfg(any(target_os="android",test))]
fn chat_bottom_inset(height:f32,top:f32,nav:f32,composer:f32,position:Option<f32>,chat:bool)->f32{
    let bottom=if chat{
        let fallback=(height-nav-composer).max(top+32.0);
        let end=position.filter(|y|*y>top+32.0&&*y<=height+2.0).unwrap_or(fallback);
        (height-end).max(0.0)
    }else{nav.min(48.0)};
    bottom.min((height-top-40.0).max(0.0))
}
#[cfg(test)]
mod comfort_layout_tests{
    use super::chat_bottom_inset;
    #[test] fn closed_keyboard_reserves_composer_once(){
        assert_eq!(chat_bottom_inset(800.,24.,24.,52.,Some(724.),true),76.);
    }
    #[test] fn open_keyboard_uses_actual_composer_boundary(){
        assert_eq!(chat_bottom_inset(800.,24.,320.,52.,Some(428.),true),372.);
        // Renderer already resized: there must not be a second IME deduction.
        assert_eq!(chat_bottom_inset(480.,24.,320.,52.,Some(428.),true),52.);
    }
    #[test] fn device_list_has_no_composer_inset(){
        assert_eq!(chat_bottom_inset(800.,24.,24.,52.,Some(428.),false),24.);
    }
}
fn format_file_size(len:u64)->String{if len<1024{format!("{len} Б")}else if len<1024*1024{format!("{:.1} КБ",len as f64/1024.0)}else{format!("{:.2} МБ",len as f64/1048576.0)}}
fn online(chat: &Chat) -> bool { chat.seen.map(|t| t.elapsed() < Duration::from_secs(12)).unwrap_or(false) }
fn initials(name: &str) -> String { name.chars().filter(|c| c.is_alphanumeric()).take(2).flat_map(char::to_uppercase).collect() }
fn avatar_color(i: u8) -> Color32 {
    [Color32::from_rgb(65, 113, 169), Color32::from_rgb(53, 134, 106), Color32::from_rgb(133, 98, 167), Color32::from_rgb(156, 112, 52)][(i % 4) as usize]
}
fn accent(dark: bool) -> Color32 { if dark { Color32::from_rgb(162,211,137) } else { Color32::from_rgb(55,105,38) } }
fn apply_theme(ctx:&egui::Context,dark:bool){
    let theme=if dark{egui::Theme::Dark}else{egui::Theme::Light};
    ctx.set_theme(theme);
    let mut v=if dark{egui::Visuals::dark()}else{egui::Visuals::light()};
    v.panel_fill=if dark{Color32::from_rgb(46,46,49)}else{Color32::from_rgb(247,247,245)};
    v.window_fill=if dark{Color32::from_rgb(51,51,55)}else{Color32::WHITE};
    v.override_text_color=Some(if dark{Color32::from_rgb(235,238,244)}else{Color32::from_rgb(29,34,44)});
    v.widgets.inactive.bg_fill=if dark{Color32::from_rgb(83,89,82)}else{Color32::from_rgb(238,232,220)};
    v.widgets.hovered.bg_fill=if dark{Color32::from_rgb(94,103,91)}else{Color32::from_rgb(224,217,201)};
    v.widgets.noninteractive.fg_stroke.color=if dark{Color32::from_rgb(174,184,197)}else{Color32::from_rgb(89,101,115)};
    v.extreme_bg_color=v.widgets.inactive.bg_fill;
    v.selection.bg_fill=if dark{Color32::from_rgb(56,100,61)}else{Color32::from_rgb(201,232,153)};
    v.selection.stroke.color=accent(dark);
    v.widgets.active.bg_fill=if dark{Color32::from_rgb(61,100,66)}else{Color32::from_rgb(207,230,180)};
    v.widgets.open.bg_fill=v.widgets.active.bg_fill;
    for w in [&mut v.widgets.inactive,&mut v.widgets.hovered,&mut v.widgets.active]{w.corner_radius=egui::CornerRadius::same(12);}
    ctx.set_visuals_of(theme,v);
    #[cfg(not(target_os="android"))]
    ctx.style_mut_of(theme,|style|{for (kind,font) in &mut style.text_styles{font.size=match kind{egui::TextStyle::Heading=>21.0,egui::TextStyle::Small=>13.0,_=>15.0};}style.spacing.item_spacing=egui::vec2(9.0,8.0);style.spacing.interact_size.y=28.0;});
}
#[cfg(not(target_os = "android"))]
fn open_media(path: &std::path::Path) -> std::io::Result<()> {
    #[cfg(target_os = "windows")]
    { std::process::Command::new("explorer.exe").arg(path).spawn().map(|_| ()) }
    #[cfg(target_os = "macos")]
    { std::process::Command::new("open").arg(path).spawn().map(|_| ()) }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    { std::process::Command::new("xdg-open").arg(path).spawn().map(|_| ()) }
}
#[cfg(not(target_os = "android"))]
fn open_folder(path: &std::path::Path) -> std::io::Result<()> {
    #[cfg(target_os = "windows")]
    let command = "explorer.exe";
    #[cfg(target_os = "macos")]
    let command = "open";
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let command = "xdg-open";
    std::process::Command::new(command).arg(path).spawn().map(|_| ())
}
#[cfg(not(target_os = "android"))]
pub fn desktop() -> eframe::Result<()> {
    let base = std::env::var_os("LOCALAPPDATA").or_else(|| std::env::var_os("HOME")).map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Easy");
    #[cfg(target_os="windows")]
    let _instance=match windows_tray::single_instance(&base){Ok(Some(lock))=>lock,Ok(None)=>return Ok(()),Err(e)=>{windows_tray::startup_error(&format!("Не удалось запустить Дружок: {e}"));return Ok(());}};
    let mut viewport=egui::ViewportBuilder::default().with_inner_size([960.0,650.0]).with_min_inner_size([350.0,450.0]);
    if let Some(im)=brand::image(){let (width,height)=im.dimensions();viewport=viewport.with_icon(egui::IconData{rgba:im.into_raw(),width,height});}
    eframe::run_native("Дружок", eframe::NativeOptions { viewport, ..Default::default() }, Box::new(move |cc| Ok(Box::new(Easy::new(cc, base)))))
}
#[cfg(target_os="android")]
fn android_repaint_timer(ctx:egui::Context)->std::sync::mpsc::SyncSender<Instant>{
    let (tx,rx)=std::sync::mpsc::sync_channel::<Instant>(1);
    std::thread::spawn(move||{
        while let Ok(mut deadline)=rx.recv(){
            loop{
                match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())){
                    Ok(next)=>deadline=deadline.min(next),
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout)=>{ctx.request_repaint();break;},
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected)=>return,
                }
            }
        }
    });
    tx
}
#[cfg(target_os="android")]
#[no_mangle]
fn android_main(_app:winit::platform::android::activity::AndroidApp) {}
#[cfg(target_os="android")]
mod android_native;
#[cfg(target_os = "android")]
fn android_log(message: &str) {
    #[link(name = "log")]
    extern "C" { fn __android_log_write(priority: i32, tag: *const std::ffi::c_char, text: *const std::ffi::c_char) -> i32; }
    if let Ok(message) = std::ffi::CString::new(message) {
        unsafe { __android_log_write(4, b"EasyRust\0".as_ptr().cast(), message.as_ptr()); }
    }
}

#[cfg(all(test,not(target_os="android")))]
mod theme_tests{
    use super::*;
    #[test]
    fn saved_theme_wins_over_system_theme_on_first_frame(){
        for dark in [true,false]{
            let ctx=egui::Context::default();apply_theme(&ctx,dark);
            let expected=if dark{egui::Theme::Dark}else{egui::Theme::Light};
            let opposite=if dark{egui::Theme::Light}else{egui::Theme::Dark};
            let _=ctx.run(egui::RawInput{system_theme:Some(opposite),..Default::default()},|ctx|{
                assert_eq!(ctx.theme(),expected);assert_eq!(ctx.style().visuals.dark_mode,dark);
                assert_eq!(ctx.style().visuals.panel_fill,if dark{Color32::from_rgb(46,46,49)}else{Color32::from_rgb(247,247,245)});
            });
        }
    }
}

#[cfg(all(test,not(target_os="android")))]
mod sidebar_tests{
    use super::*;
    #[test]
    fn panel_never_creeps_from_content_overflow(){
        let ctx=egui::Context::default();
        for dark in [false,true]{
            apply_theme(&ctx,dark);
            for width in [960.0,620.0,1400.0,960.0]{
                let expected=device_panel_width(width,300.0);
                for _ in 0..120{
                    let _=ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(width,650.0))),..Default::default()},|ctx|{
                        let panel=bounded_device_panel(ctx,300.0,|ui|{
                            egui::ScrollArea::vertical().auto_shrink([false,false]).show(ui,|ui|{
                                // Deliberate overflow models long labels and content layout rounding.
                                ui.allocate_space(egui::vec2(ui.available_width()+12.0,48.0));
                                ui.label("Very long device name Android Redmi pad pro archive-2026-11-15.tar.gz");
                            });
                        });
                        assert!((panel.response.rect.width()-expected).abs()<=1.0,"panel grew: {:?}",panel.response.rect);
                        assert!(ctx.available_rect().width()>=width-expected-2.0);
                        egui::CentralPanel::default().show(ctx,|ui|{ui.label("Chat");});
                    });
                }
            }
        }
    }
}
