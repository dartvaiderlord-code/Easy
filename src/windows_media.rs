use std::{path::{Path, PathBuf}, time::Instant};
#[link(name = "winmm")]
extern "system" {
    fn mciSendStringW(command: *const u16, result: *mut u16, size: u32, callback: *mut std::ffi::c_void) -> u32;
    fn mciGetErrorStringW(error: u32, text: *mut u16, size: u32) -> i32;
}
fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() }
fn command(s: &str) -> Result<String, String> {
    let cmd = wide(s);
    let mut out = [0u16; 512];
    let code = unsafe { mciSendStringW(cmd.as_ptr(), out.as_mut_ptr(), out.len() as u32, std::ptr::null_mut()) };
    if code != 0 {
        let mut err = [0u16; 512];
        unsafe { mciGetErrorStringW(code, err.as_mut_ptr(), err.len() as u32); }
        return Err(format!("MCI {code}: {}", String::from_utf16_lossy(&err[..err.iter().position(|v| *v == 0).unwrap_or(err.len())])));
    }
    Ok(String::from_utf16_lossy(&out[..out.iter().position(|v| *v == 0).unwrap_or(out.len())]))
}
pub struct Recorder { pub started: Instant, pub peer: String, path: PathBuf }
impl Recorder {
    pub fn start(dir: &Path, peer: String) -> Result<Self, String> {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let path = dir.join(format!("voice-{}.wav", uuid::Uuid::new_v4()));
        command("open new type waveaudio alias easyrec")?;
        if let Err(e) = command("record easyrec") { let _ = command("close easyrec"); return Err(e); }
        Ok(Self { started: Instant::now(), peer, path })
    }
    pub fn finish(self) -> Result<(String, PathBuf), String> {
        command("stop easyrec")?;
        command(&format!("save easyrec \"{}\"", self.path.display()))?;
        command("close easyrec")?;
        Ok((self.peer.clone(), self.path.clone()))
    }
}
impl Drop for Recorder { fn drop(&mut self) { let _ = command("close easyrec"); } }
pub struct Player { pub name: String, pub paused: bool }
impl Player {
    pub fn start(path: &Path, name: String) -> Result<Self, String> {
        if path.to_string_lossy().contains('"') { return Err("Invalid media path".into()); }
        command(&format!("open \"{}\" alias easyplay", path.display()))?;
        if let Err(e) = command("play easyplay") { let _ = command("close easyplay"); return Err(e); }
        Ok(Self { name, paused: false })
    }
    pub fn toggle(&mut self) -> Result<(), String> {
        command(if self.paused { "resume easyplay" } else { "pause easyplay" })?;
        self.paused = !self.paused;
        Ok(())
    }
    pub fn restart(&mut self) -> Result<(), String> {
        command("seek easyplay to start")?;
        command("play easyplay")?;
        self.paused = false;
        Ok(())
    }
}
impl Drop for Player { fn drop(&mut self) { let _ = command("close easyplay"); } }
