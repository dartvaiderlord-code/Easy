//! Experimental LAN protocol v1. Plain TCP, not authenticated.
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write, Seek, SeekFrom},
    net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket},
    path::{Path, PathBuf},
    sync::{atomic::{AtomicBool, AtomicUsize, Ordering}, mpsc::{self, SyncSender}, Arc, RwLock},
    thread,
    time::{Duration, Instant},
};
use uuid::Uuid;
const PORT: u16 = 45871;
const MAGIC: &str = "easy-lan-v1";
const HEADER_MAX: usize = 64 * 1024;
const FILE_MAX: u64 = 64 * 1024 * 1024 * 1024;
const TEXT_MAX: usize = 32 * 1024;
const BLOCK: usize = 256 * 1024;
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Identity { pub id: String, pub name: String }
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Peer { pub who: Identity, pub addr: IpAddr }
#[derive(Serialize, Deserialize)]
struct Beacon { magic: String, who: Identity, #[serde(default)] reply: bool }
#[derive(Serialize, Deserialize)]
struct Header { magic: String, who: Identity, body: Body }
#[derive(Serialize, Deserialize)]
enum Body { Text(String), QueuedText { id: String, text: String }, GroupText(crate::groups::Packet), SpeedTest { len: u64 }, ResumeFile(crate::transfer::Spec), File { name: String, len: u64 } }
pub enum Event {
    Seen(Peer),
    Message(Peer, String, bool),
    Delivery { peer: String, id: String, ok: bool },
    GroupDelivery { group: String, peer: String, id: String, ok: bool },
    SpeedResult { peer: String, result: Result<f64, String> },
    FileResult { peer: String, id: String, group: Option<String>, outcome: crate::transfer::Outcome },
    FileProgress { peer: String, id: String, done: u64, total: u64, mbps: f64 },
    Attachment { peer: Peer, name: String, path: PathBuf, len: u64, mine: bool },
    Offer { peer: Peer, name: String, len: u64, reply: SyncSender<bool> },
    Progress { peer: String, done: u64, total: u64, mbps: f64 },
    Error(String),
}
/// Local-only storage policy. Protocol and durable inbox paths are unchanged.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DownloadSettings {
    pub folder:Option<PathBuf>,
    pub per_device:bool,
}
impl DownloadSettings {
    pub fn root(&self,default:&Path)->PathBuf{self.folder.clone().unwrap_or_else(||default.to_owned())}
    fn directory(&self,default:&Path,who:&Identity)->PathBuf{
        let root=self.root(default);
        if !self.per_device{return root;}
        // Prefix prevents reserved Windows device names; UUID disambiguates peers.
        let name:String=who.name.chars().take(32).map(|c|if c.is_alphanumeric()||c=='-'||c=='_'{c}else{'_'}).collect();
        let id=Uuid::parse_str(&who.id).map(|id|id.to_string()).unwrap_or_else(|_|"unknown".into());
        let suffix=format!("_{id}");
        // Reuse a peer's directory after it has been renamed.
        if let Ok(entries)=fs::read_dir(&root){
            for e in entries.flatten(){
                if e.file_type().map(|t|t.is_dir()&&!t.is_symlink()).unwrap_or(false)
                    &&e.file_name().to_string_lossy().starts_with("device-")
                    &&e.file_name().to_string_lossy().ends_with(&suffix){return e.path();}
            }
        }
        root.join(format!("device-{name}{suffix}"))
    }
}
/// Route file is stored alongside existing transfer metadata, not on the selected drive.
fn receive_directory(default:&Path,meta:&Path,route:&Path,policy:&DownloadSettings,who:&Identity)->io::Result<PathBuf>{
    if route.exists(){return crate::storage::load(route);}
    // Preserve resumability of files begun before this feature was introduced.
    if meta.exists(){return Ok(default.to_owned());}
    let target=policy.directory(default,who);
    // Do not pin a destination that cannot even be created.
    fs::create_dir_all(&target)?;
    if target!=default{crate::storage::save(route,&target)?;}
    Ok(target)
}
pub struct Network { downloads:Arc<RwLock<DownloadSettings>>, listeners:Vec<thread::JoinHandle<()>>, stop: Arc<AtomicBool>, pub who: Identity, shared_who: Arc<RwLock<Identity>>, auto_accept: Arc<AtomicBool>, known: Arc<RwLock<std::collections::HashMap<IpAddr,Instant>>>, tx: SyncSender<Event> }
impl Drop for Network { fn drop(&mut self) { self.stop.store(true, Ordering::Relaxed); for listener in self.listeners.drain(..){let _=listener.join();} } }
fn invalid(s: &str) -> io::Error { io::Error::new(io::ErrorKind::InvalidData, s) }
fn valid(w: &Identity) -> bool { Uuid::parse_str(&w.id).is_ok() && !w.name.is_empty() && w.name.len() <= 128 }
fn emit(tx: &SyncSender<Event>, e: Event) { let _ = tx.try_send(e); }
fn report(tx: &SyncSender<Event>, e: io::Error) { emit(tx, Event::Error(e.to_string())); }
pub fn startup_message(e:&io::Error)->String{
    if e.kind()==io::ErrorKind::AddrInUse||e.raw_os_error()==Some(10048){
        format!("Порт {PORT} занят. Закройте старую копию Дружка в системном трее. Сеть запустится автоматически.")
    }else{format!("Не удалось запустить сеть: {e}. Повторяем подключение.")}
}
fn phase(e:io::Error,stage:&str)->io::Error{
    let friendly=match e.kind(){
        io::ErrorKind::UnexpectedEof=>"соединение закрыто раньше времени",
        io::ErrorKind::BrokenPipe|io::ErrorKind::ConnectionReset|io::ErrorKind::ConnectionAborted=>"соединение с другим устройством оборвано",
        io::ErrorKind::TimedOut|io::ErrorKind::WouldBlock=>"истекло время ожидания",
        _=>return io::Error::new(e.kind(),format!("{stage}: {e}")),
    };
    io::Error::new(e.kind(),format!("{stage}: {friendly} ({e})"))
}
pub fn identity(dir: &Path) -> Identity {
    let path = dir.join("identity.json");
    if let Ok(b) = fs::read(&path) {
        if let Ok(w) = serde_json::from_slice::<Identity>(&b) { if valid(&w) { return w; } }
    }
    let id = Uuid::new_v4().to_string();
    let prefix = if cfg!(target_os = "android") { "Android" } else { "PC" };
    let who = Identity { name: format!("{} · {}", prefix, &id[..4]), id };
    if let Ok(b) = serde_json::to_vec(&who) { let _ = fs::write(path, b); }
    who
}
fn send_header(s: &mut TcpStream, who: Identity, body: Body) -> io::Result<()> {
    let b = serde_json::to_vec(&Header { magic: MAGIC.into(), who, body }).map_err(io::Error::other)?;
    if b.len() > HEADER_MAX { return Err(invalid("Header too large")); }
    s.write_all(&(b.len() as u32).to_be_bytes())?;
    s.write_all(&b)
}
fn read_header(s: &mut TcpStream) -> io::Result<Header> {
    let mut n = [0; 4]; s.read_exact(&mut n)?;
    let n = u32::from_be_bytes(n) as usize;
    if n == 0 || n > HEADER_MAX { return Err(invalid("Invalid header size")); }
    let mut b = vec![0; n]; s.read_exact(&mut b)?;
    let h: Header = serde_json::from_slice(&b).map_err(io::Error::other)?;
    if h.magic != MAGIC || !valid(&h.who) { return Err(invalid("Invalid peer")); }
    Ok(h)
}
fn ack(s: &mut TcpStream) -> io::Result<()> {
    let mut b = [0]; s.read_exact(&mut b)?;
    if b[0] == 1 { Ok(()) } else { Err(invalid("Transfer rejected")) }
}
fn safe_name(s: &str) -> bool {
    !s.is_empty() && s.len() <= 180 && s != "." && s != ".." &&
    !s.ends_with('.') && !s.ends_with(' ') &&
    !s.chars().any(|c| c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
}
pub(crate) fn copy_stream(mut r: impl Read, mut w: impl Write, len: u64, limit: u32,
    mut progress: impl FnMut(u64, f64)) -> io::Result<()> {
    let buffer_size = if limit == 0 { 1024 * 1024 } else { (u64::from(limit) * 1_000_000 / 8 / 20).clamp(8 * 1024, BLOCK as u64) as usize };
    let mut buf = vec![0u8; buffer_size.min(len.max(1) as usize)];
    let start = Instant::now(); let mut last = start; let mut done = 0u64; let mut last_done = 0u64;
    let rate = u64::from(limit) * 1_000_000 / 8;
    while done < len {
        let n = ((len - done).min(buf.len() as u64)) as usize;
        let n=loop{match r.read(&mut buf[..n]){Ok(0)=>return Err(io::Error::new(io::ErrorKind::UnexpectedEof,format!("Получено {done} из {len} байт"))),Ok(n)=>break n,Err(e) if e.kind()==io::ErrorKind::Interrupted=>continue,Err(e)=>return Err(phase(e,"Чтение данных"))}};
        if rate > 0 {
            let target = Duration::from_secs_f64((done + n as u64) as f64 / rate as f64);
            if let Some(wait) = target.checked_sub(start.elapsed()) { thread::sleep(wait); }
        }
        w.write_all(&buf[..n]).map_err(|e|phase(e,"Запись данных"))?;
        done += n as u64;
        let elapsed = last.elapsed();
        if elapsed >= Duration::from_millis(250) || done == len {
            progress(done, (done - last_done) as f64 * 8.0 / 1e6 / elapsed.as_secs_f64().max(0.001));
            last = Instant::now();
            last_done = done;
        }
    }
    w.flush()
}
fn incoming(s: TcpStream, addr: IpAddr, tx: &SyncSender<Event>, dir: &Path, own: &str, auto_accept: &AtomicBool) -> io::Result<()> {
    incoming_with_downloads(s,addr,tx,dir,own,auto_accept,&DownloadSettings::default())
}
fn incoming_with_downloads(mut s: TcpStream, addr: IpAddr, tx: &SyncSender<Event>, dir: &Path, own: &str, auto_accept: &AtomicBool, downloads:&DownloadSettings) -> io::Result<()> {
    s.set_nonblocking(false)?;
    s.set_read_timeout(Some(Duration::from_secs(30)))?;
    s.set_write_timeout(Some(Duration::from_secs(120)))?;
    let h = read_header(&mut s).map_err(|e|phase(e,"Приём заголовка"))?;
    if h.who.id == own { return Err(invalid("Self connection")); }
    let peer = Peer { who: h.who, addr };
    emit(tx,Event::Seen(peer.clone()));
    match h.body {
        Body::Text(text) => {
            if text.len() > TEXT_MAX { return Err(invalid("Message too long")); }
            crate::storage::put_inbox(&dir.with_file_name("inbox"), peer, crate::storage::Message::new(crate::storage::Content::Text(text), false))?;
            s.write_all(&[1])?;
        }
        Body::QueuedText { id, text } => {
            if Uuid::parse_str(&id).is_err() || text.is_empty() || text.len() > TEXT_MAX { return Err(invalid("Invalid message")); }
            let mut message = crate::storage::Message::new(crate::storage::Content::Text(text), false);
            message.id = Some(id);
            crate::storage::put_inbox(&dir.with_file_name("inbox"), peer, message)?;
            s.write_all(&[1])?;
        }
        Body::GroupText(packet) => {
            if !packet.valid(&peer.who.id, own) { return Err(invalid("Invalid group message")); }
            crate::storage::put_group_inbox(&dir.with_file_name("inbox"), peer, packet)?;
            s.write_all(&[1])?;
        }
        Body::SpeedTest { len } => {
            if len != 16 * 1024 * 1024 { return Err(invalid("Invalid speed test size")); }
            s.write_all(&[1])?;
            copy_stream(&mut s, io::sink(), len, 0, |_,_| {})?;
            s.write_all(&[1])?;
        }
        Body::ResumeFile(spec) => {
            receive_resumable_with_downloads(&mut s, peer, spec, tx, dir, own, auto_accept,downloads)?;
        }
        Body::File { name, len } => {
            if !safe_name(&name) || len > FILE_MAX { return Err(invalid("Invalid file metadata")); }
            if !auto_accept.load(Ordering::Relaxed) {
                let (reply, rx) = mpsc::sync_channel(1);
                tx.try_send(Event::Offer { peer: peer.clone(), name: name.clone(), len, reply }).map_err(|_| invalid("Receiver busy"))?;
                if !rx.recv_timeout(Duration::from_secs(90)).unwrap_or(false) {
                    s.write_all(&[0])?; return Ok(());
                }
            }
            let target=downloads.directory(dir,&peer.who);
            fs::create_dir_all(&target)?;
            let id = Uuid::new_v4();
            let temp = target.join(format!("{}.part", id));
            let dest = target.join(format!("{}_{}", id, name));
            let f = OpenOptions::new().write(true).create_new(true).open(&temp)?;
            let result: io::Result<()> = (|| {
                s.write_all(&[1])?;
                copy_stream(&mut s, f, len, 0, |done, mbps| emit(tx, Event::Progress { peer: peer.who.id.clone(), done, total: len, mbps }))?;
                fs::rename(&temp, &dest)?;
                crate::storage::put_inbox(&dir.with_file_name("inbox"), peer, crate::storage::Message::new(crate::storage::Content::File { name, path: dest, len }, false))?;
                s.write_all(&[1])?;
                Ok(())
            })();
            if result.is_err() { let _ = fs::remove_file(&temp); }
            result?;
        }
    }
    Ok(())
}
fn remember_ip(known:&RwLock<std::collections::HashMap<IpAddr,Instant>>,ip:IpAddr){
    if !ip.is_ipv4()||ip.is_unspecified()||ip.is_multicast(){return;}
    let mut p=known.write().unwrap();
    if p.len()<64||p.contains_key(&ip){p.insert(ip,Instant::now());}
}
impl Network {
    pub fn start(who: Identity, dir: PathBuf, tx: SyncSender<Event>, accept: bool) -> io::Result<Self> {
        Self::start_with_downloads(who,dir,tx,accept,DownloadSettings::default())
    }
    pub fn start_with_downloads(who: Identity, dir: PathBuf, tx: SyncSender<Event>, accept: bool, policy:DownloadSettings) -> io::Result<Self> {
        let udp = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, PORT))?;
        udp.set_broadcast(true)?;
        udp.set_read_timeout(Some(Duration::from_millis(500)))?;
        let tcp = TcpListener::bind((Ipv4Addr::UNSPECIFIED, PORT))?;
        tcp.set_nonblocking(true)?;
        let stop = Arc::new(AtomicBool::new(false));
        let auto_accept = Arc::new(AtomicBool::new(accept));
        let shared_who = Arc::new(RwLock::new(who.clone()));
        let known=Arc::new(RwLock::new(std::collections::HashMap::<IpAddr,Instant>::new()));
        let (st, t, w, peers) = (stop.clone(), tx.clone(), shared_who.clone(), known.clone());
        let discovery=thread::spawn(move || {
            let own_id = w.read().unwrap().id.clone();
            let mut last: Option<Instant> = None; let mut buf = [0u8; 1024];
            while !st.load(Ordering::Relaxed) {
                if last.map_or(true, |v| v.elapsed() >= Duration::from_secs(3)) {
                    if let Ok(packet) = serde_json::to_vec(&Beacon { magic: MAGIC.into(), who: w.read().unwrap().clone(), reply:false }) {
                        let _ = udp.send_to(&packet, (Ipv4Addr::BROADCAST, PORT));
                        let targets:Vec<_>={
                            let mut p=peers.write().unwrap();
                            p.retain(|_,seen|seen.elapsed()<Duration::from_secs(300));
                            p.keys().copied().take(64).collect()
                        };
                        for ip in targets {let _=udp.send_to(&packet,SocketAddr::new(ip,PORT));}
                    } last = Some(Instant::now());
                }
                if let Ok((n, addr)) = udp.recv_from(&mut buf) {
                    if let Ok(b) = serde_json::from_slice::<Beacon>(&buf[..n]) {
                        if b.magic == MAGIC && valid(&b.who) && b.who.id != own_id {
                            remember_ip(&peers,addr.ip());
                            if !b.reply {
                                if let Ok(packet)=serde_json::to_vec(&Beacon{magic:MAGIC.into(),who:w.read().unwrap().clone(),reply:true}){
                                    let _=udp.send_to(&packet,SocketAddr::new(addr.ip(),PORT));
                                }
                            }
                            emit(&t, Event::Seen(Peer { who: b.who, addr: addr.ip() }));
                        }
                    }
                }
            }
        });
        let downloads=Arc::new(RwLock::new(policy));
        let server_downloads=downloads.clone();
        let (st, t, own, accept) = (stop.clone(), tx.clone(), who.id.clone(), auto_accept.clone());
        let server=thread::spawn(move || {
            let active = Arc::new(AtomicUsize::new(0));
            while !st.load(Ordering::Relaxed) {
                match tcp.accept() {
                    Ok((s, addr)) => {
                        if active.load(Ordering::Relaxed) >= 8 { continue; }
                        active.fetch_add(1, Ordering::Relaxed);
                        let (t, dir, own, a, accept) = (t.clone(), dir.clone(), own.clone(), active.clone(), accept.clone());
                        let downloads=server_downloads.read().unwrap().clone();
                        thread::spawn(move || {
                            if let Err(e) = incoming_with_downloads(s, addr.ip(), &t, &dir, &own, &accept,&downloads) { report(&t, phase(e,&format!("Приём от {}",addr.ip()))); }
                            a.fetch_sub(1, Ordering::Relaxed);
                        });
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => thread::sleep(Duration::from_millis(50)),
                    Err(e) => { report(&t, e); break; }
                }
            }
        });
        Ok(Self { downloads,listeners:vec![discovery,server],stop, who, shared_who, auto_accept, known, tx })
    }
    pub fn set_downloads(&self,policy:DownloadSettings){*self.downloads.write().unwrap()=policy;}
    pub fn remember(&self,ip:IpAddr){remember_ip(&self.known,ip);}
    pub fn set_auto_accept(&self, value: bool) { self.auto_accept.store(value, Ordering::Relaxed); }
    pub fn send_queued(&self, peer: Peer, id: String, text: String) {
        let (who, tx) = (self.who.clone(), self.tx.clone());
        thread::spawn(move || {
            let ok = (|| -> io::Result<()> {
                let mut s = connect(&peer)?;
                s.set_read_timeout(Some(Duration::from_secs(20)))?;
                send_header(&mut s, who, Body::QueuedText { id: id.clone(), text })?;
                ack(&mut s)
            })().is_ok();
            let _ = tx.send(Event::Delivery { peer: peer.who.id, id, ok });
        });
    }
    pub fn send_group(&self, peer: Peer, packet: crate::groups::Packet) {
        let (who, tx) = (self.who.clone(), self.tx.clone());
        thread::spawn(move || {
            let group = packet.group.id.clone();
            let id = packet.id.clone();
            let ok = (|| -> io::Result<()> {
                let mut s = connect(&peer)?;
                s.set_read_timeout(Some(Duration::from_secs(20)))?;
                send_header(&mut s, who, Body::GroupText(packet))?;
                ack(&mut s)
            })().is_ok();
            let _ = tx.send(Event::GroupDelivery { group, peer: peer.who.id, id, ok });
        });
    }
    pub fn speed_test(&self, peer: Peer) {
        let (who, tx) = (self.who.clone(), self.tx.clone());
        thread::spawn(move || {
            let result = (|| -> io::Result<f64> {
                let len = 16 * 1024 * 1024;
                let mut s = connect(&peer)?;
                s.set_read_timeout(Some(Duration::from_secs(15)))?;
                s.set_write_timeout(Some(Duration::from_secs(15)))?;
                send_header(&mut s, who, Body::SpeedTest { len })?;
                ack(&mut s)?;
                let start = Instant::now();
                copy_stream(io::repeat(0x5a), &mut s, len, 0, |_,_| {})?;
                ack(&mut s)?;
                Ok(len as f64 * 8.0 / 1e6 / start.elapsed().as_secs_f64().max(0.001))
            })().map_err(|e| e.to_string());
            let _ = tx.send(Event::SpeedResult { peer: peer.who.name, result });
        });
    }
    pub fn send_resumable(&self, peer: Peer, id: String, path: PathBuf, name: String, len: u64, group: Option<crate::groups::GroupInfo>, time: u64, limit: u32) {
        let (who, tx) = (self.who.clone(), self.tx.clone());
        thread::spawn(move || {
            let group_id = group.as_ref().map(|g|g.id.clone());
            let outcome = send_resumable_inner(&who, &peer, &id, &path, &name, len, group, time, limit, &tx);
            let _ = tx.send(Event::FileResult { peer: peer.who.id, id, group: group_id, outcome });
        });
    }
    pub fn rename(&mut self, dir: &Path, name: &str) -> io::Result<()> {
        let next = Identity { id: self.who.id.clone(), name: name.trim().to_owned() };
        if !valid(&next) { return Err(invalid("Invalid device name")); }
        crate::storage::save(&dir.join("identity.json"), &next)?;
        self.who = next.clone();
        *self.shared_who.write().unwrap() = next;
        Ok(())
    }
    pub fn send(&self, peer: Peer, text: Option<String>, file: Option<PathBuf>, limit: u32) {
        let (who, tx) = (self.who.clone(), self.tx.clone());
        thread::spawn(move || {
            if let Some(text) = text {
                let result = (|| -> io::Result<()> {
                    if text.len() > TEXT_MAX { return Err(invalid("Message too long")); }
                    let mut s = connect(&peer)?;
                    send_header(&mut s, who, Body::Text(text.clone()))?;
                    ack(&mut s)?;
                    let _ = tx.send(Event::Message(peer, text, true));
                    Ok(())
                })();
                if let Err(e) = result { report(&tx, e); }
            } else if let Some(path) = file {
                if let Err(e) = send_one(&who, &peer, path, limit, &tx) { report(&tx, e); }
            }
        });
    }
    pub fn send_files(&self, peer: Peer, paths: Vec<PathBuf>, limit: u32) {
        let (who, tx) = (self.who.clone(), self.tx.clone());
        thread::spawn(move || {
            for path in paths {
                if let Err(e) = send_one(&who, &peer, path, limit, &tx) { report(&tx, e); }
            }
        });
    }
}
type ActiveTransfers = std::sync::Mutex<std::collections::HashSet<String>>;
static ACTIVE_TRANSFERS: std::sync::OnceLock<ActiveTransfers> = std::sync::OnceLock::new();
struct TransferGuard(String);
impl Drop for TransferGuard {
    fn drop(&mut self) { if let Some(set) = ACTIVE_TRANSFERS.get() { set.lock().unwrap().remove(&self.0); } }
}
fn receive_resumable(s: &mut TcpStream, peer: Peer, spec: crate::transfer::Spec, tx: &SyncSender<Event>, dir: &Path, own: &str, auto_accept: &AtomicBool) -> io::Result<()> {
    receive_resumable_with_downloads(s,peer,spec,tx,dir,own,auto_accept,&DownloadSettings::default())
}
fn receive_resumable_with_downloads(s: &mut TcpStream, peer: Peer, spec: crate::transfer::Spec, tx: &SyncSender<Event>, dir: &Path, own: &str, auto_accept: &AtomicBool, downloads:&DownloadSettings) -> io::Result<()> {
    use crate::{storage, transfer};
    if Uuid::parse_str(&spec.id).is_err() || !safe_name(&spec.name) || spec.len > FILE_MAX || !transfer::valid_hash(&spec.hash) ||
        spec.group.as_ref().map(|g| !g.valid(&peer.who.id,own)).unwrap_or(false) {
        s.write_all(&[2])?; return Ok(());
    }
    let key = format!("{}_{}",peer.who.id,spec.id);
    let active = ACTIVE_TRANSFERS.get_or_init(|| std::sync::Mutex::new(Default::default()));
    if !active.lock().unwrap().insert(key.clone()) { s.write_all(&[3])?; return Ok(()); }
    let _guard = TransferGuard(key.clone());
    let resume_dir = dir.with_file_name("partial");
    if let Err(e)=fs::create_dir_all(dir).and_then(|_|fs::create_dir_all(&resume_dir)){s.write_all(&[3])?;return Err(phase(e,"Создание хранилища"));}
    let meta_path = resume_dir.join(format!("{key}.json"));
    let route_path=resume_dir.join(format!("{key}.route.json"));
    if meta_path.exists() {
        let old: transfer::Spec = match storage::load(&meta_path){Ok(v)=>v,Err(e)=>{s.write_all(&[3])?;return Err(phase(e,"Чтение метаданных докачки"));}};
        if old != spec { s.write_all(&[2])?; return Ok(()); }
    } else {
        if !auto_accept.load(Ordering::Relaxed) {
            let (reply, rx) = mpsc::sync_channel(1);
            let name = match &spec.group { Some(g) => format!("{} · {}",g.name,spec.name), None => spec.name.clone() };
            tx.try_send(Event::Offer { peer: peer.clone(), name, len: spec.len, reply }).map_err(|_| invalid("Receiver busy"))?;
            match rx.recv_timeout(Duration::from_secs(90)) {
                Ok(true) => {},
                Ok(false) => { s.write_all(&[0])?; return Ok(()); },
                Err(_) => return Err(invalid("Offer expired")),
            }
        }
    }
    let target=match receive_directory(dir,&meta_path,&route_path,downloads,&peer.who).and_then(|p|{fs::create_dir_all(&p)?;Ok(p)}){
        Ok(p)=>p,Err(e)=>{s.write_all(&[3])?;return Err(io::Error::new(e.kind(),format!("Папка загрузок недоступна: {e}")));}
    };
    if !meta_path.exists(){if let Err(e)=storage::save(&meta_path,&spec){s.write_all(&[3])?;return Err(phase(e,"Сохранение метаданных докачки"));}}
    // Keep temporary data on the same volume as the destination for an atomic rename.
    let part=if target==dir{resume_dir.join(format!("{key}.part"))}else{target.join(format!(".druzhok-{key}.part"))};
    let dest=target.join(format!("{key}_{}",spec.name));
    let already_complete=dest.exists();
    let offset = if already_complete {
        if fs::metadata(&dest)?.len() != spec.len || transfer::hash_file(&dest)? != spec.hash { s.write_all(&[2])?; return Ok(()); }
        spec.len
    } else { match transfer::resume_offset(&part,spec.len){Ok(n)=>n,Err(e)=>{s.write_all(&[3])?;return Err(e);}} };
    // Do not advertise readiness until the destination can actually be opened.
    let mut output=if already_complete{None}else{match OpenOptions::new().create(true).append(true).open(&part){
        Ok(file)=>Some(file),Err(e)=>{s.write_all(&[3])?;return Err(io::Error::new(e.kind(),format!("Не удалось открыть файл для приёма: {e}")));}
    }};
    s.set_read_timeout(Some(Duration::from_secs(120)))?;
    s.write_all(&[1])?;
    s.write_all(&offset.to_be_bytes())?;
    if let Some(mut file)=output.take(){
        let result = copy_stream(&mut *s, &mut file, spec.len-offset, 0, |done,mbps| emit(tx,Event::Progress { peer:peer.who.id.clone(),done:offset+done,total:spec.len,mbps }));
        // Keep complete written blocks on failure. The next session uses the actual length.
        file.sync_all().map_err(|e|phase(e,"Запись файла на диск"))?;
        result.map_err(|e|phase(e,"Приём файла прерван"))?;
        drop(file);
        if transfer::hash_file(&part)? != spec.hash {
            fs::remove_file(&part)?;
            s.write_all(&[2])?;
            return Ok(());
        }
        fs::rename(&part,&dest).map_err(|e|phase(e,"Сохранение готового файла"))?;
    }
    let content = storage::Content::File { name:spec.name.clone(),path:dest,len:spec.len };
    if let Some(group) = spec.group {
        let packet = crate::groups::Packet { group,id:spec.id,text:spec.name,time:spec.time };
        storage::put_group_file_inbox(&dir.with_file_name("inbox"),peer,packet,content)?;
    } else {
        let mut message = storage::Message::new(content,false);
        message.id = Some(spec.id);
        storage::put_inbox(&dir.with_file_name("inbox"),peer,message)?;
    }
    s.write_all(&[1])?;
    Ok(())
}
fn send_resumable_inner(who: &Identity, peer: &Peer, id: &str, path: &Path, name: &str, len: u64, group: Option<crate::groups::GroupInfo>, time: u64, limit: u32, tx: &SyncSender<Event>) -> crate::transfer::Outcome {
    send_resumable_via(who,peer,id,path,name,len,group,time,limit,tx,cfg!(target_os="android")||crate::zero_copy::fallback_required(),||connect(peer))
}
fn send_resumable_via(who:&Identity,peer:&Peer,id:&str,path:&Path,name:&str,len:u64,group:Option<crate::groups::GroupInfo>,time:u64,limit:u32,tx:&SyncSender<Event>,buffered:bool,connect_to:impl Fn()->io::Result<TcpStream>)->crate::transfer::Outcome{
    use crate::transfer::{self, Outcome};
    let mut file = match File::open(path) { Ok(f)=>f,Err(e)=>return Outcome::Paused(format!("Исходный файл: {e}")) };
    if !safe_name(name) || len > FILE_MAX || file.metadata().map(|m|!m.is_file() || m.len()!=len).unwrap_or(true) {
        return Outcome::Paused("Исходный файл изменён или недоступен".into());
    }
    let hash = match transfer::hash_file(path) { Ok(h)=>h,Err(e)=>return Outcome::Paused(e.to_string()) };
    let spec = transfer::Spec { id:id.into(),name:name.into(),len,hash,group,time };
    let mut native_failed=false;
    let mut run = || -> io::Result<Outcome> {
        let mut s = connect_to().map_err(|e|phase(e,"Подключение к получателю"))?;
        // Allow a slow device to hash the completed file before confirming.
        s.set_read_timeout(Some(Duration::from_secs(600)))?;
        send_header(&mut s,who.clone(),Body::ResumeFile(spec.clone())).map_err(|e|phase(e,"Отправка заголовка"))?;
        let mut status = [0]; s.read_exact(&mut status).map_err(|e|phase(e,"Ожидание разрешения на приём"))?;
        match status[0] {
            0 => return Ok(Outcome::Paused("Получатель отклонил файл".into())),
            2 => return Ok(Outcome::Paused("Получатель отклонил метаданные или контрольную сумму".into())),
            3 => return Ok(Outcome::Retry("Получатель занят или не смог открыть файл для записи".into())),
            1 => {},
            _ => return Err(invalid("Invalid resume response")),
        }
        let mut bytes=[0;8]; s.read_exact(&mut bytes).map_err(|e|phase(e,"Получение позиции докачки"))?;
        let offset=u64::from_be_bytes(bytes);
        if offset>len { return Ok(Outcome::Paused("Некорректная позиция докачки".into())); }
        file.seek(SeekFrom::Start(offset))?;
        emit(tx,Event::FileProgress {peer:peer.who.id.clone(),id:id.into(),done:offset,total:len,mbps:0.0});
        let progress=|done,mbps|emit(tx,Event::FileProgress {peer:peer.who.id.clone(),id:id.into(),done:offset+done,total:len,mbps});
        if buffered{copy_stream(&mut file,&mut s,len-offset,limit,progress).map_err(|e|phase(e,"Передача содержимого файла"))?;}
        else if let Err(e)=crate::zero_copy::send(&mut file,&mut s,len-offset,limit,progress){native_failed=true;return Err(e);}
        // A final ACK is sent only after the receiver verifies and persists the file.
        s.read_exact(&mut status).map_err(|e|phase(e,"Ожидание подтверждения сохранения"))?;
        match status[0] {
            1 => Ok(Outcome::Done),
            2 => Ok(Outcome::Paused("Контрольная сумма не совпала; повторите передачу".into())),
            _ => Err(invalid("Invalid file acknowledgement")),
        }
    };
    // Android uses the safe buffered path by default; it still streams in 1 MiB blocks.
    // A native failure on desktop disables acceleration for subsequent attempts in this process.
    let result=run();
    if native_failed{crate::zero_copy::require_fallback();}
    result.unwrap_or_else(|e|Outcome::Retry(e.to_string()))
}
fn connect(peer: &Peer) -> io::Result<TcpStream> {
    let s = TcpStream::connect_timeout(&SocketAddr::new(peer.addr, PORT), Duration::from_secs(5))?;
    s.set_nodelay(true)?;
    s.set_read_timeout(Some(Duration::from_secs(100)))?;
    s.set_write_timeout(Some(Duration::from_secs(120)))?;
    Ok(s)
}
fn send_one(who: &Identity, peer: &Peer, path: PathBuf, limit: u32, tx: &SyncSender<Event>) -> io::Result<()> {
    let mut f = File::open(&path)?;
    let meta = f.metadata()?;
    let len = meta.len();
    let name = path.file_name().and_then(|v| v.to_str()).ok_or_else(|| invalid("Invalid file name"))?.to_owned();
    if !meta.is_file() || !safe_name(&name) || len > FILE_MAX { return Err(invalid("Unsupported file")); }
    let mut s = connect(peer)?;
    send_header(&mut s, who.clone(), Body::File { name: name.clone(), len })?;
    ack(&mut s)?;
    crate::zero_copy::send(&mut f, &mut s, len, limit, |done, mbps| emit(tx, Event::Progress { peer: peer.who.id.clone(), done, total: len, mbps }))?;
    ack(&mut s)?;
    let _ = tx.send(Event::Attachment { peer: peer.clone(), name, path, len, mine: true });
    Ok(())

}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn port_conflict_has_actionable_message(){let msg=startup_message(&io::Error::new(io::ErrorKind::AddrInUse,"busy"));assert!(msg.contains("45871")&&msg.contains("тре"));}
    #[test] fn beacon_backwards_compatible() {
        let who=Identity{id:Uuid::new_v4().to_string(),name:"phone".into()};
        let old=serde_json::json!({"magic":MAGIC,"who":who});
        let b:Beacon=serde_json::from_value(old).unwrap();
        assert!(!b.reply);
        let reply=Beacon{magic:MAGIC.into(),who:b.who,reply:true};
        assert!(serde_json::from_slice::<Beacon>(&serde_json::to_vec(&reply).unwrap()).unwrap().reply);
    }
    #[test] fn exact_copy() {
        let data = vec![42; BLOCK * 3 + 17]; let mut out = Vec::new();
        copy_stream(&data[..], &mut out, data.len() as u64, 0, |_,_|{}).unwrap();
        assert_eq!(data, out);
    }
    #[test] fn resumes_over_tcp_after_disconnect() {
        use crate::transfer::{Spec,hash_file};
        use std::net::Shutdown;
        let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
        fs::create_dir_all(&root).unwrap();
        let data = vec![19u8; 2*1024*1024+23];
        let source = root.join("source");
        fs::write(&source,&data).unwrap();
        let peer = Peer { who:Identity {id:Uuid::new_v4().to_string(),name:"sender".into()},addr:"127.0.0.1".parse().unwrap() };
        let spec = Spec {id:Uuid::new_v4().to_string(),name:"test.bin".into(),len:data.len() as u64,hash:hash_file(&source).unwrap(),group:None,time:1};
        let dir = root.join("received");
        for attempt in 0..2 {
            let listener=TcpListener::bind("127.0.0.1:0").unwrap();
            let addr=listener.local_addr().unwrap();
            let (p,sp,d)=(peer.clone(),spec.clone(),dir.clone());
            let worker=thread::spawn(move|| {
                let (mut s,_)=listener.accept().unwrap();
                s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let (tx,_rx)=mpsc::sync_channel(32);
                receive_resumable(&mut s,p,sp,&tx,&d,"receiver",&AtomicBool::new(true))
            });
            let mut s=TcpStream::connect(addr).unwrap();
            s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut status=[0];s.read_exact(&mut status).unwrap();assert_eq!(status,[1]);
            let mut offset=[0;8];s.read_exact(&mut offset).unwrap();
            let pos=u64::from_be_bytes(offset) as usize;
            if attempt==0 {
                assert_eq!(pos,0);
                s.write_all(&data[..1024*1024]).unwrap();
                s.shutdown(Shutdown::Both).unwrap();
                assert!(worker.join().unwrap().is_err());
            } else {
                assert_eq!(pos,1024*1024);
                s.write_all(&data[pos..]).unwrap();
                s.read_exact(&mut status).unwrap();assert_eq!(status,[1]);
                worker.join().unwrap().unwrap();
            }
        }
        let dest=dir.join(format!("{}_{}_{}",peer.who.id,spec.id,spec.name));
        assert_eq!(fs::read(dest).unwrap(),data);
        fs::remove_dir_all(root).unwrap();
    }
    #[test] fn buffered_sender_delivers_and_resumes_with_verified_bytes(){
        use crate::transfer::{Spec,Outcome};
        let root=std::env::temp_dir().join(Uuid::new_v4().to_string());
        fs::create_dir_all(&root).unwrap();
        let data:Vec<u8>=(0..3*1024*1024+53).map(|i|(i%251) as u8).collect();
        let src=root.join("source.bin");fs::write(&src,&data).unwrap();
        let who=Identity{id:Uuid::new_v4().to_string(),name:"Android".into()};
        let peer=Peer{who:Identity{id:Uuid::new_v4().to_string(),name:"Windows".into()},addr:"127.0.0.1".parse().unwrap()};
        let id=Uuid::new_v4().to_string();
        let spec=Spec{id:id.clone(),name:"файл.bin".into(),len:data.len() as u64,hash:crate::transfer::hash_file(&src).unwrap(),group:None,time:1};
        let dir=root.join("received");
        let partial=root.join("partial");fs::create_dir_all(&partial).unwrap();
        let key=format!("{}_{}",who.id,id);
        crate::storage::save(&partial.join(format!("{key}.json")),&spec).unwrap();
        fs::write(partial.join(format!("{key}.part")),&data[..1024*1024]).unwrap();
        let listener=TcpListener::bind("127.0.0.1:0").unwrap();
        let addr=listener.local_addr().unwrap();let (rx_dir,own)=(dir.clone(),peer.who.id.clone());
        let worker=thread::spawn(move||{
            let (socket,addr)=listener.accept().unwrap();
            let (tx,_rx)=mpsc::sync_channel(64);
            incoming(socket,addr.ip(),&tx,&rx_dir,&own,&AtomicBool::new(true))
        });
        let (tx,_rx)=mpsc::sync_channel(64);
        let outcome=send_resumable_via(&who,&peer,&id,&src,&spec.name,spec.len,None,1,0,&tx,true,||{
            let socket=TcpStream::connect(addr)?;socket.set_write_timeout(Some(Duration::from_secs(5)))?;Ok(socket)
        });
        assert!(matches!(outcome,Outcome::Done),"{outcome:?}");
        worker.join().unwrap().unwrap();
        assert_eq!(fs::read(dir.join(format!("{key}_{}",spec.name))).unwrap(),data);
        assert_eq!(fs::read_dir(root.join("inbox")).unwrap().count(),1);
        fs::remove_dir_all(root).unwrap();
    }
    #[test] fn custom_download_survives_interrupted_tcp_and_folder_change(){
        use crate::transfer::{Spec,Outcome};
        let root=std::env::temp_dir().join(Uuid::new_v4().to_string());
        fs::create_dir_all(&root).unwrap();
        let data:Vec<u8>=(0..2*1024*1024+53).map(|i|(i%251) as u8).collect();
        let src=root.join("source.bin");fs::write(&src,&data).unwrap();
        let who=Identity{id:Uuid::new_v4().to_string(),name:"Tablet".into()};
        let peer=Peer{who:Identity{id:Uuid::new_v4().to_string(),name:"Windows".into()},addr:"127.0.0.1".parse().unwrap()};
        let id=Uuid::new_v4().to_string();
        let spec=Spec{id:id.clone(),name:"received.bin".into(),len:data.len() as u64,hash:crate::transfer::hash_file(&src).unwrap(),group:None,time:1};
        let dir=root.join("received");
        let first=DownloadSettings{folder:Some(root.join("first")),per_device:true};
        let target=first.directory(&dir,&who);
        let key=format!("{}_{}",who.id,id);
        let listener=TcpListener::bind("127.0.0.1:0").unwrap();
        let addr=listener.local_addr().unwrap();let (rx_dir,own)=(dir.clone(),peer.who.id.clone());
        let worker=thread::spawn(move||{
            let (socket,addr)=listener.accept().unwrap();socket.set_nonblocking(true).unwrap();
            let (tx,_rx)=mpsc::sync_channel(64);
            incoming_with_downloads(socket,addr.ip(),&tx,&rx_dir,&own,&AtomicBool::new(true),&first)
        });
        let mut socket=TcpStream::connect(addr).unwrap();socket.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        send_header(&mut socket,who.clone(),Body::ResumeFile(spec.clone())).unwrap();
        let mut ready=[0u8;9];socket.read_exact(&mut ready).unwrap();assert_eq!(ready,[1,0,0,0,0,0,0,0,0]);
        socket.write_all(&data[..12345]).unwrap();socket.shutdown(std::net::Shutdown::Write).unwrap();drop(socket);
        assert!(worker.join().unwrap().is_err());
        let part=target.join(format!(".druzhok-{key}.part"));
        assert_eq!(fs::metadata(&part).unwrap().len(),12345);
        let second=DownloadSettings{folder:Some(root.join("second")),per_device:false};
        let listener=TcpListener::bind("127.0.0.1:0").unwrap();
        let addr=listener.local_addr().unwrap();let (rx_dir,own)=(dir.clone(),peer.who.id.clone());
        let worker=thread::spawn(move||{
            let (socket,addr)=listener.accept().unwrap();
            let (tx,_rx)=mpsc::sync_channel(64);
            incoming_with_downloads(socket,addr.ip(),&tx,&rx_dir,&own,&AtomicBool::new(true),&second)
        });
        let (tx,_rx)=mpsc::sync_channel(64);
        let outcome=send_resumable_via(&who,&peer,&id,&src,&spec.name,spec.len,None,1,0,&tx,true,||{
            let socket=TcpStream::connect(addr)?;socket.set_write_timeout(Some(Duration::from_secs(5)))?;Ok(socket)
        });
        assert!(matches!(outcome,Outcome::Done),"{outcome:?}");
        worker.join().unwrap().unwrap();
        let dest=target.join(format!("{key}_{}",spec.name));
        assert_eq!(fs::read(&dest).unwrap(),data);
        assert!(!part.exists());assert!(!root.join("second").exists());
        let inbox=fs::read_dir(root.join("inbox")).unwrap().next().unwrap().unwrap().path();
        let item:crate::storage::InboxItem=crate::storage::load(&inbox).unwrap();
        assert!(matches!(item.message.content,crate::storage::Content::File{path,..} if path==dest));
        fs::remove_dir_all(root).unwrap();
    }
    #[test] fn downloads_route_survives_policy_change_and_legacy_resume(){
        let root=std::env::temp_dir().join(Uuid::new_v4().to_string());
        fs::create_dir_all(&root).unwrap();
        let default=root.join("received");let first=root.join("first");let second=root.join("second");
        let meta=root.join("meta.json");let route=root.join("route.json");
        let mut who=Identity{id:Uuid::new_v4().to_string(),name:"Tablet / test".into()};
        let policy=DownloadSettings{folder:Some(first.clone()),per_device:true};
        let target=receive_directory(&default,&meta,&route,&policy,&who).unwrap();
        assert_eq!(target.parent(),Some(first.as_path()));fs::create_dir_all(&target).unwrap();
        assert!(target.file_name().unwrap().to_string_lossy().ends_with(&who.id));
        who.name="Renamed".into();assert_eq!(policy.directory(&default,&who),target);
        let next=DownloadSettings{folder:Some(second.clone()),per_device:false};
        assert_eq!(receive_directory(&default,&meta,&route,&next,&who).unwrap(),target);
        fs::write(&meta,b"legacy").unwrap();fs::remove_file(&route).unwrap();
        assert_eq!(receive_directory(&default,&meta,&route,&next,&who).unwrap(),default);
        fs::remove_dir_all(root).unwrap();
    }
    #[test] fn receiver_does_not_accept_unwritable_partial(){
        let root=std::env::temp_dir().join(Uuid::new_v4().to_string());
        let dir=root.join("received");
        let partial=root.join("partial");
        fs::create_dir_all(&partial).unwrap();
        let peer=Peer{who:Identity{id:Uuid::new_v4().to_string(),name:"phone".into()},addr:"127.0.0.1".parse().unwrap()};
        let spec=crate::transfer::Spec{id:Uuid::new_v4().to_string(),name:"test.bin".into(),len:1024*1024,hash:"0".repeat(64),group:None,time:1};
        let key=format!("{}_{}",peer.who.id,spec.id);
        // A directory at the partial file path must never be treated as a writable file.
        fs::create_dir(partial.join(format!("{key}.part"))).unwrap();
        let listener=TcpListener::bind("127.0.0.1:0").unwrap();
        let addr=listener.local_addr().unwrap();
        let worker=thread::spawn(move||{
            let (mut socket,_)=listener.accept().unwrap();
            let (tx,_rx)=mpsc::sync_channel(32);
            receive_resumable(&mut socket,peer,spec,&tx,&dir,"receiver",&AtomicBool::new(true))
        });
        let mut socket=TcpStream::connect(addr).unwrap();socket.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut status=[0];socket.read_exact(&mut status).unwrap();assert_eq!(status,[3]);
        assert!(worker.join().unwrap().is_err());fs::remove_dir_all(root).unwrap();
    }
    #[test] fn tiny_and_empty_transfers() {
        let mut out = Vec::new();
        copy_stream(&[][..], &mut out, 0, 0, |_,_|{}).unwrap();
        copy_stream(&[7][..], &mut out, 1, 0, |_,_|{}).unwrap();
        assert_eq!(out, vec![7]);
    }
    #[test] fn rejects_truncated_data() {
        assert!(copy_stream(&[1u8][..], Vec::new(), 2, 0, |_,_|{}).is_err());
    }
    #[test] fn filenames() {
        assert!(safe_name("photo.png"));
        for bad in ["../x", "..", "a/b", "a\\b", "C:x", "x.", "x\n"] { assert!(!safe_name(bad)); }
    }
    #[test] fn rate_limit() {
        let start = Instant::now();
        copy_stream(&vec![0u8; 125_000][..], Vec::new(), 125_000, 1, |_,_|{}).unwrap();
        assert!(start.elapsed() >= Duration::from_millis(990));
    }
}
