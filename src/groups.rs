use serde::{Deserialize, Serialize};
use crate::net::Identity;
use std::collections::HashSet;
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct GroupInfo { pub id: String, pub name: String, pub members: Vec<Identity> }
impl GroupInfo {
    pub fn valid(&self, sender: &str, recipient: &str) -> bool {
        let mut ids = HashSet::new();
        uuid::Uuid::parse_str(&self.id).is_ok() && !self.name.trim().is_empty() && self.name.len() <= 128 &&
        (3..=16).contains(&self.members.len()) &&
        self.members.iter().all(|m| uuid::Uuid::parse_str(&m.id).is_ok() && !m.name.trim().is_empty() && m.name.len() <= 128 && ids.insert(m.id.as_str())) &&
        ids.contains(sender) && ids.contains(recipient)
    }
    pub fn same_members(&self, other: &Self) -> bool {
        self.id == other.id && self.name == other.name && self.members.len() == other.members.len() &&
        self.members.iter().all(|a| other.members.iter().any(|b| a.id == b.id))
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Packet { pub group: GroupInfo, pub id: String, pub text: String, pub time: u64 }
impl Packet {
    pub fn valid(&self, sender: &str, recipient: &str) -> bool {
        self.group.valid(sender, recipient) && uuid::Uuid::parse_str(&self.id).is_ok() && !self.text.trim().is_empty() && self.text.len() <= 16 * 1024
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Entry { pub packet: Packet, pub sender: Identity, pub pending: Vec<String>, #[serde(default)] pub file: Option<crate::storage::Content>, #[serde(default)] pub file_errors: std::collections::HashMap<String,String> }
#[derive(Clone, Serialize, Deserialize)]
pub struct Group { pub info: GroupInfo, pub messages: Vec<Entry> }
pub fn now() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs() }
#[cfg(test)]
mod tests {
    use super::*;
    fn person(name: &str) -> Identity { Identity { id: uuid::Uuid::new_v4().to_string(), name: name.into() } }
    #[test] fn membership_validation() {
        let a = person("a"); let b = person("b"); let c = person("c");
        let mut g = GroupInfo { id: uuid::Uuid::new_v4().to_string(), name: "Home".into(), members: vec![a.clone(), b.clone(), c] };
        assert!(g.valid(&a.id, &b.id));
        assert!(!g.valid(&a.id, "stranger"));
        g.members.push(a.clone());
        assert!(!g.valid(&a.id, &b.id));
    }
}
