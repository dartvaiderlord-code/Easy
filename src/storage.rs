use serde::{Serialize, Deserialize, de::DeserializeOwned};
use std::{fs, io::{self, Write}, path::{Path, PathBuf}, time::{SystemTime, UNIX_EPOCH}};
use crate::net::Peer;
pub const DEFAULT_MESSAGE_SIZE: u8 = 17;
pub const MESSAGE_SIZES: std::ops::RangeInclusive<u8> = 12..=30;

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    #[cfg_attr(target_os = "android", serde(skip))]
    pub message_font_size: u8,
    pub dark: bool, pub unlimited: bool, pub limit: u32, pub auto_accept: bool, pub tray: bool, pub autostart: bool, pub background: bool, pub notifications:bool, pub open_on_click:bool, pub downloads:crate::net::DownloadSettings }
impl Default for Settings {
    fn default() -> Self { Self { message_font_size: DEFAULT_MESSAGE_SIZE, dark: true, unlimited: true, limit: 100, auto_accept: true, tray: true, autostart: true, background: true, notifications:true, open_on_click:false, downloads:Default::default() } }
}
#[derive(Clone, Serialize, Deserialize)]
pub enum Content { Text(String), File { name: String, path: PathBuf, len: u64 } }
#[derive(Clone, Serialize, Deserialize)]
pub struct Message { pub content: Content, pub mine: bool, pub time: u64, #[serde(default)] pub id: Option<String>, #[serde(default)] pub pending: bool, #[serde(default)] pub file_error: Option<String> }
impl Message {
    pub fn new(content: Content, mine: bool) -> Self {
        Self { content, mine, time: SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs(), id: None, pending: false, file_error: None }
    }
    pub fn queued(text: String) -> Self {
        let mut m = Self::new(Content::Text(text), true);
        m.id = Some(uuid::Uuid::new_v4().to_string());
        m.pending = true;
        m
    }
    pub fn summary(&self) -> &str { match &self.content { Content::Text(t) => t, Content::File { name, .. } => name } }
}
#[derive(Serialize, Deserialize)]
pub struct InboxItem { pub peer: Peer, pub message: Message, #[serde(default)] pub group: Option<crate::groups::Packet> }
pub fn put_inbox(dir: &Path, peer: Peer, mut message: Message) -> io::Result<()> {
    if message.id.is_none() { message.id = Some(uuid::Uuid::new_v4().to_string()); }
    fs::create_dir_all(dir)?;
    let path = dir.join(format!("{}.json", uuid::Uuid::new_v4()));
    save(&path, &InboxItem { peer, message, group: None })
}
pub fn put_group_inbox(dir: &Path, peer: Peer, packet: crate::groups::Packet) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let path = dir.join(format!("{}.json", uuid::Uuid::new_v4()));
    let mut message = Message::new(Content::Text(packet.text.clone()), false);
    message.id = Some(packet.id.clone());
    save(&path, &InboxItem { peer, message, group: Some(packet) })
}
pub fn put_group_file_inbox(dir: &Path, peer: Peer, packet: crate::groups::Packet, content: Content) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let path = dir.join(format!("{}.json", uuid::Uuid::new_v4()));
    let mut message = Message::new(content, false);
    message.id = Some(packet.id.clone());
    save(&path, &InboxItem { peer, message, group: Some(packet) })
}
#[derive(Serialize, Deserialize)]
pub struct SavedChat { pub peer: Peer, pub messages: Vec<Message> }
pub fn load<T: DeserializeOwned>(path: &Path) -> io::Result<T> {
    serde_json::from_reader(fs::File::open(path)?).map_err(io::Error::other)
}
pub fn save<T: Serialize + ?Sized>(path: &Path, value: &T) -> io::Result<()> {
    let tmp = path.with_extension("tmp");
    {
        let mut f = fs::File::create(&tmp)?;
        serde_json::to_writer(&mut f, value).map_err(io::Error::other)?;
        f.flush()?;
        f.sync_all()?;
    }
    fs::rename(tmp, path)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn inbox_is_durable_and_unique() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let peer = Peer { who: crate::net::Identity { id: uuid::Uuid::new_v4().to_string(), name: "test".into() }, addr: "127.0.0.1".parse().unwrap() };
        for _ in 0..2 { put_inbox(&dir, peer.clone(), Message::new(Content::Text("hi".into()), false)).unwrap(); }
        let items: Vec<InboxItem> = fs::read_dir(&dir).unwrap().map(|p| load(&p.unwrap().path()).unwrap()).collect();
        assert_eq!(items.len(), 2);
        assert_ne!(items[0].message.id, items[1].message.id);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test] fn queue_round_trip_and_legacy() {
        let m = Message::queued("hello".into());
        let decoded: Message = serde_json::from_slice(&serde_json::to_vec(&m).unwrap()).unwrap();
        assert!(decoded.pending);
        assert_eq!(m.id, decoded.id);
        let legacy: Message = serde_json::from_str(r#"{"content":{"Text":"old"},"mine":true,"time":1}"#).unwrap();
        assert!(!legacy.pending && legacy.id.is_none());
    }
    #[test]
    fn legacy_settings_keep_preferences_and_default_message_size() {
        let old: Settings = serde_json::from_str(r#"{"dark":false,"limit":333}"#).unwrap();
        assert_eq!(old.message_font_size, 17);
        assert!(!old.dark);
        assert_eq!(old.limit, 333);
    }
    #[test] fn settings_round_trip() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        let s = Settings {
            #[cfg(not(target_os = "android"))]
            message_font_size: 25,
            dark: false, unlimited: false, limit: 333, downloads:crate::net::DownloadSettings{folder:Some(dir.join("custom")),per_device:true}, ..Settings::default() };
        save(&path, &s).unwrap();
        assert!(load::<Settings>(&path).unwrap() == s);
        save(&path, &Settings::default()).unwrap();
        assert!(load::<Settings>(&path).unwrap().unlimited);
        fs::remove_dir_all(dir).unwrap();
    }
}
