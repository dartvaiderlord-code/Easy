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

#[repr(C)]
struct Guid { a:u32,b:u16,c:u16,d:[u8;8] }
#[repr(C)]
struct Size { x:i32,y:i32 }
#[repr(C)]
struct Bitmap { kind:i32,width:i32,height:i32,stride:i32,planes:u16,bits:u16,data:*mut core::ffi::c_void }
#[repr(C)]
struct BitmapInfo { size:u32,width:i32,height:i32,planes:u16,bits:u16,compression:u32,image_size:u32,xppm:i32,yppm:i32,used:u32,important:u32,color:u32 }
#[link(name="ole32")]
extern "system"{fn CoInitializeEx(reserved:*mut core::ffi::c_void,flags:u32)->i32;fn CoUninitialize();}
#[link(name="shell32")]
extern "system"{fn SHCreateItemFromParsingName(path:*const u16,ctx:usize,iid:*const Guid,out:*mut *mut core::ffi::c_void)->i32;}
#[link(name="gdi32")]
extern "system"{fn GetObjectW(object:isize,size:i32,out:*mut core::ffi::c_void)->i32;fn GetDIBits(dc:isize,bmp:isize,start:u32,lines:u32,data:*mut core::ffi::c_void,info:*mut BitmapInfo,usage:u32)->i32;fn CreateCompatibleDC(dc:isize)->isize;fn DeleteDC(dc:isize)->i32;fn DeleteObject(obj:isize)->i32;}
pub fn video_thumbnail(path:&Path)->Option<image::RgbaImage>{
    use std::os::windows::ffi::OsStrExt;
    let wide:Vec<u16>=path.as_os_str().encode_wide().chain(Some(0)).collect();
    // IShellItemImageFactory, thumbnail-only (not generic file icon).
    const IID:Guid=Guid{a:0xbcc18b79,b:0xba16,c:0x442f,d:[0x80,0xc4,0x8a,0x59,0xc3,0x0c,0x46,0x3b]};
    unsafe{
        let hr=CoInitializeEx(std::ptr::null_mut(),2);
        if hr<0{return None;}
        struct Com;impl Drop for Com{fn drop(&mut self){unsafe{CoUninitialize();}}}
        let _com=Com;
        let mut item=std::ptr::null_mut();
        if SHCreateItemFromParsingName(wide.as_ptr(),0,&IID,&mut item)<0||item.is_null(){return None;}
        let table=*(item as *const *const usize);
        let get:extern "system" fn(*mut core::ffi::c_void,Size,u32,*mut isize)->i32=std::mem::transmute(*table.add(3));
        let release:extern "system" fn(*mut core::ffi::c_void)->u32=std::mem::transmute(*table.add(2));
        let mut bitmap=0isize;let hr=get(item,Size{x:360,y:240},8,&mut bitmap);release(item);
        if hr<0||bitmap==0{return None;}
        struct Bmp(isize);impl Drop for Bmp{fn drop(&mut self){unsafe{DeleteObject(self.0);}}}
        let _bitmap=Bmp(bitmap);
        let mut b:Bitmap=std::mem::zeroed();
        if GetObjectW(bitmap,std::mem::size_of::<Bitmap>() as i32,(&mut b as *mut Bitmap).cast())==0{return None;}
        let (width,height)=(b.width,b.height.abs());if width<=0||height<=0||width>2048||height>2048{return None;}
        let mut data=vec![0u8;width as usize*height as usize*4];
        let mut info=BitmapInfo{size:40,width,height:-height,planes:1,bits:32,compression:0,image_size:0,xppm:0,yppm:0,used:0,important:0,color:0};
        let dc=CreateCompatibleDC(0);if dc==0{return None;}
        let rows=GetDIBits(dc,bitmap,0,height as u32,data.as_mut_ptr().cast(),&mut info,0);DeleteDC(dc);if rows!=height{return None;}
        for px in data.chunks_exact_mut(4){px.swap(0,2);px[3]=255;}
        image::RgbaImage::from_raw(width as u32,height as u32,data)
    }
}
