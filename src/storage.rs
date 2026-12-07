use serde::{Serialize, Deserialize, de::DeserializeOwned};
use std::{fs, io::{self, Write}, path::{Path, PathBuf}, time::{SystemTime, UNIX_EPOCH}};
use crate::net::Peer;
#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings { pub dark: bool, pub unlimited: bool, pub limit: u32, pub avatar: u8 }
impl Default for Settings {
    fn default() -> Self { Self { dark: true, unlimited: true, limit: 100, avatar: 0 } }
}
#[derive(Clone, Serialize, Deserialize)]
pub enum Content { Text(String), File { name: String, path: PathBuf, len: u64 } }
#[derive(Clone, Serialize, Deserialize)]
pub struct Message { pub content: Content, pub mine: bool, pub time: u64 }
impl Message {
    pub fn new(content: Content, mine: bool) -> Self {
        Self { content, mine, time: SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() }
    }
    pub fn summary(&self) -> &str { match &self.content { Content::Text(t) => t, Content::File { name, .. } => name } }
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
    #[test] fn settings_round_trip() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        let s = Settings { dark: false, unlimited: false, limit: 333, avatar: 2 };
        save(&path, &s).unwrap();
        assert!(load::<Settings>(&path).unwrap() == s);
        save(&path, &Settings::default()).unwrap();
        assert!(load::<Settings>(&path).unwrap().unlimited);
        fs::remove_dir_all(dir).unwrap();
    }
}
