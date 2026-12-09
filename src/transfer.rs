use serde::{Serialize, Deserialize};
use sha2::{Digest, Sha256};
use std::{io::{self, Read}, fs::File, path::Path};
use crate::groups::GroupInfo;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Spec {
    pub id: String, pub name: String, pub len: u64, pub hash: String,
    pub group: Option<GroupInfo>, pub time: u64,
}
pub fn hash_file(path: &Path) -> io::Result<String> {
    let mut f = File::open(path)?;
    let mut hash = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 { break; }
        hash.update(&buf[..n]);
    }
    Ok(format!("{:x}", hash.finalize()))
}
#[derive(Debug)]
pub enum Outcome { Done, Retry(String), Paused(String) }
pub fn valid_hash(hash: &str) -> bool { hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) }

// A prefix survives network errors. Never append beyond the announced size.
pub fn resume_offset(path: &Path, len: u64) -> io::Result<u64> {
    let n = match std::fs::metadata(path) {
        Ok(m) if m.is_file() => m.len(),
        Ok(_) => return Err(io::Error::new(io::ErrorKind::InvalidData,"Partial path is not a regular file")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => 0,
        Err(e) => return Err(e),
    };
    if n > len { return Err(io::Error::new(io::ErrorKind::InvalidData, "Invalid partial file size")); }
    Ok(n)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn partial_survives_and_hash_matches() {
        use std::io::Write;
        let path = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        std::fs::write(&path, b"a").unwrap();
        assert_eq!(resume_offset(&path, 3).unwrap(),1);
        std::fs::OpenOptions::new().append(true).open(&path).unwrap().write_all(b"bc").unwrap();
        assert_eq!(resume_offset(&path,3).unwrap(),3);
        assert!(resume_offset(&path,2).is_err());
        assert_eq!(hash_file(&path).unwrap(),"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        std::fs::remove_file(path).unwrap();
    }
}
