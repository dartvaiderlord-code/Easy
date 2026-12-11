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
#[repr(C)]
struct WaveFormatEx {
    format_tag:u16, channels:u16, samples_per_sec:u32, avg_bytes_per_sec:u32,
    block_align:u16, bits_per_sample:u16, extra_size:u16,
}
#[repr(C)]
struct WaveHeader {
    data:*mut i8, buffer_length:u32, bytes_recorded:u32, user:usize,
    flags:u32, loops:u32, next:*mut WaveHeader, reserved:usize,
}
#[link(name="winmm")]
extern "system" {
    fn waveInGetNumDevs()->u32;
    fn waveInOpen(handle:*mut *mut std::ffi::c_void,device:u32,format:*const WaveFormatEx,callback:usize,instance:usize,flags:u32)->u32;
    fn waveInPrepareHeader(handle:*mut std::ffi::c_void,header:*mut WaveHeader,size:u32)->u32;
    fn waveInAddBuffer(handle:*mut std::ffi::c_void,header:*mut WaveHeader,size:u32)->u32;
    fn waveInStart(handle:*mut std::ffi::c_void)->u32;
    fn waveInStop(handle:*mut std::ffi::c_void)->u32;
    fn waveInReset(handle:*mut std::ffi::c_void)->u32;
    fn waveInUnprepareHeader(handle:*mut std::ffi::c_void,header:*mut WaveHeader,size:u32)->u32;
    fn waveInClose(handle:*mut std::ffi::c_void)->u32;
    fn waveInGetErrorTextW(error:u32,text:*mut u16,size:u32)->u32;
}
const WAVE_MAPPER:u32=u32::MAX;
const SAMPLE_RATE:u32=16_000;
const CHANNELS:u16=1;
const BITS_PER_SAMPLE:u16=16;
const MAX_RECORD_SECONDS:u32=301;
fn wave_error(code:u32)->String{
    let mut text=[0u16;512];
    unsafe{waveInGetErrorTextW(code,text.as_mut_ptr(),text.len() as u32);}
    let end=text.iter().position(|c|*c==0).unwrap_or(text.len());
    let message=String::from_utf16_lossy(&text[..end]);
    if message.is_empty(){format!("ошибка Windows {code}")}else{message}
}
fn write_wav(path:&Path,pcm:&[u8],sample_rate:u32,channels:u16)->Result<(),String>{
    if pcm.is_empty(){return Err("Микрофон не записал звук. Проверьте устройство ввода и разрешения Windows.".into());}
    let len=u32::try_from(pcm.len()).map_err(|_|"Запись слишком большая".to_owned())?;
    let riff=len.checked_add(36).ok_or_else(||"Запись слишком большая".to_owned())?;
    let mut file=std::fs::File::create(path).map_err(|e|format!("Не удалось сохранить запись: {e}"))?;
    use std::io::Write;
    file.write_all(b"RIFF").and_then(|_|file.write_all(&riff.to_le_bytes()))
        .and_then(|_|file.write_all(b"WAVEfmt "))
        .and_then(|_|file.write_all(&16u32.to_le_bytes()))
        .and_then(|_|file.write_all(&1u16.to_le_bytes()))
        .and_then(|_|file.write_all(&channels.to_le_bytes()))
        .and_then(|_|file.write_all(&sample_rate.to_le_bytes()))
        .and_then(|_|file.write_all(&(sample_rate*channels as u32*(BITS_PER_SAMPLE as u32/8)).to_le_bytes()))
        .and_then(|_|file.write_all(&(channels*(BITS_PER_SAMPLE/8)).to_le_bytes()))
        .and_then(|_|file.write_all(&BITS_PER_SAMPLE.to_le_bytes()))
        .and_then(|_|file.write_all(b"data"))
        .and_then(|_|file.write_all(&len.to_le_bytes()))
        .and_then(|_|file.write_all(pcm))
        .and_then(|_|file.flush())
        .and_then(|_|file.sync_all())
        .map_err(|e|format!("Не удалось сохранить голосовое сообщение: {e}"))
}
pub struct Recorder {
    pub started:Instant,
    pub peer:String,
    path:PathBuf,
    handle:Option<*mut std::ffi::c_void>,
    header:Box<WaveHeader>,
    buffer:Vec<u8>,
    sample_rate:u32,
    channels:u16,
    prepared:bool,
}
impl Recorder {
    pub fn start(dir:&Path,peer:String)->Result<Self,String>{
        if unsafe{waveInGetNumDevs()}==0{
            return Err("Windows не обнаружил микрофон. Подключите устройство ввода и проверьте его в настройках звука.".into());
        }
        std::fs::create_dir_all(dir).map_err(|e|format!("Папка голосовых сообщений: {e}"))?;
        let path=dir.join(format!("voice-{}.wav",uuid::Uuid::new_v4()));
        // Prefer a compact voice format, then fall back to common device-native rates.
        let mut selected=None;
        let mut last_error=0;
        for (rate,channels) in [(SAMPLE_RATE,CHANNELS),(48_000,1),(44_100,1),(48_000,2),(44_100,2)]{
            let format=WaveFormatEx{
                format_tag:1,channels,samples_per_sec:rate,
                avg_bytes_per_sec:rate*channels as u32*(BITS_PER_SAMPLE as u32/8),
                block_align:channels*(BITS_PER_SAMPLE/8),bits_per_sample:BITS_PER_SAMPLE,extra_size:0,
            };
            let mut candidate=std::ptr::null_mut();
            let result=unsafe{waveInOpen(&mut candidate,WAVE_MAPPER,&format,0,0,0)};
            if result==0{selected=Some((candidate,rate,channels));break;}
            last_error=result;
        }
        let Some((handle,sample_rate,channels))=selected else{
            return Err(format!("Не удалось открыть микрофон: {}. Проверьте разрешение для классических приложений в Параметры Windows → Конфиденциальность и безопасность → Микрофон.",wave_error(last_error)));
        };
        let byte_count=(sample_rate as usize)*(channels as usize)*(BITS_PER_SAMPLE as usize/8)*(MAX_RECORD_SECONDS as usize);
        let mut buffer=vec![0u8;byte_count];
        let header=Box::new(WaveHeader{
            data:buffer.as_mut_ptr().cast(),buffer_length:byte_count as u32,bytes_recorded:0,
            user:0,flags:0,loops:0,next:std::ptr::null_mut(),reserved:0,
        });
        let mut recorder=Self{started:Instant::now(),peer,path,handle:Some(handle),header,buffer,sample_rate,channels,prepared:false};
        let size=std::mem::size_of::<WaveHeader>() as u32;
        let prepared=unsafe{waveInPrepareHeader(handle,&mut *recorder.header,size)};
        if prepared!=0{return Err(format!("Не удалось подготовить запись: {}",wave_error(prepared)));}
        recorder.prepared=true;
        let queued=unsafe{waveInAddBuffer(handle,&mut *recorder.header,size)};
        if queued!=0{return Err(format!("Не удалось запустить буфер микрофона: {}",wave_error(queued)));}
        let started=unsafe{waveInStart(handle)};
        if started!=0{return Err(format!("Не удалось начать запись: {}",wave_error(started)));}
        Ok(recorder)
    }
    pub fn finish(mut self)->Result<(String,PathBuf),String>{
        let handle=self.handle.ok_or_else(||"Запись уже остановлена".to_owned())?;
        let stopped=unsafe{waveInStop(handle)};
        if stopped!=0{return Err(format!("Не удалось остановить микрофон: {}",wave_error(stopped)));}
        let reset=unsafe{waveInReset(handle)};
        if reset!=0{return Err(format!("Не удалось завершить запись: {}",wave_error(reset)));}
        let bytes=(self.header.bytes_recorded as usize).min(self.buffer.len());
        if self.prepared{
            let unprepared=unsafe{waveInUnprepareHeader(handle,&mut *self.header,std::mem::size_of::<WaveHeader>() as u32)};
            if unprepared!=0{return Err(format!("Не удалось закрыть буфер микрофона: {}",wave_error(unprepared)));}
            self.prepared=false;
        }
        let closed=unsafe{waveInClose(handle)};
        if closed!=0{return Err(format!("Не удалось закрыть микрофон: {}",wave_error(closed)));}
        self.handle=None;
        write_wav(&self.path,&self.buffer[..bytes],self.sample_rate,self.channels)?;
        Ok((self.peer.clone(),self.path.clone()))
    }
}
impl Drop for Recorder{
    fn drop(&mut self){
        if let Some(handle)=self.handle.take(){
            unsafe{
                let _=waveInStop(handle);
                let _=waveInReset(handle);
                if self.prepared{
                    let _=waveInUnprepareHeader(handle,&mut *self.header,std::mem::size_of::<WaveHeader>() as u32);
                    self.prepared=false;
                }
                let _=waveInClose(handle);
            }
        }
    }
}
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
