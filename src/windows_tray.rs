use eframe::egui;
use tray_icon::{Icon, TrayIcon, TrayIconBuilder, TrayIconEvent, MouseButton, MouseButtonState, menu::{Menu, MenuItem, MenuEvent}};
use std::sync::{Arc,atomic::{AtomicU8,AtomicBool,Ordering}};
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Action { Open, Quit }
const OPEN:u8=1;
const QUIT:u8=2;
#[derive(Default)]
struct Commands { pending:AtomicU8, stopped:AtomicBool }
impl Commands {
    fn enqueue(&self,action:Action){self.pending.fetch_max(match action{Action::Open=>OPEN,Action::Quit=>QUIT},Ordering::AcqRel);}
    fn take(&self)->Option<Action>{match self.pending.swap(0,Ordering::AcqRel){OPEN=>Some(Action::Open),QUIT=>Some(Action::Quit),_=>None}}
}
#[link(name="user32")]
extern "system" {
    fn ShowWindowAsync(hwnd:isize,cmd:i32)->i32;
    fn SetForegroundWindow(hwnd:isize)->i32;
    fn IsWindow(hwnd:isize)->i32;
    fn IsWindowVisible(hwnd:isize)->i32;
    fn IsIconic(hwnd:isize)->i32;
}
fn wake_window(hwnd:isize,action:Action,ctx:&egui::Context,commands:&Commands){
    if commands.stopped.load(Ordering::Acquire){return;}
    commands.enqueue(action);
    // Hidden windows may not receive egui update calls. Wake the actual HWND.
    unsafe{
        if IsWindow(hwnd)!=0{
            if IsIconic(hwnd)!=0{ShowWindowAsync(hwnd,9);}
            else if IsWindowVisible(hwnd)==0{ShowWindowAsync(hwnd,5);}
            if action==Action::Open{SetForegroundWindow(hwnd);}
        }
    }
    ctx.request_repaint();
}
pub struct Tray { _icon: TrayIcon, _open: MenuItem, _quit: MenuItem, commands:Arc<Commands>, notifications:std::sync::mpsc::SyncSender<(String,String)> }
impl Drop for Tray{fn drop(&mut self){self.commands.stopped.store(true,Ordering::Release);}}

impl Tray {
    pub fn new(ctx: &egui::Context, hwnd:isize, data:&std::path::Path) -> Result<Self, Box<dyn std::error::Error>> {
        let menu = Menu::new();
        let open = MenuItem::new("Открыть Интерком", true, None);
        let quit = MenuItem::new("Выйти", true, None);
        menu.append(&open)?;
        menu.append(&quit)?;
        let rgba=crate::brand::image().map(|im|image::imageops::resize(&im,32,32,image::imageops::FilterType::Lanczos3).into_raw()).unwrap_or_else(||vec![0;32*32*4]);
        let icon = TrayIconBuilder::new().with_tooltip("Интерком · локальная сеть")
            .with_icon(Icon::from_rgba(rgba, 32, 32)?).with_menu(Box::new(menu))
            .with_menu_on_left_click(false).build()?;
        let commands=Arc::new(Commands::default());
        let open_id=open.id().clone();let quit_id=quit.id().clone();
        let menu_ctx=ctx.clone();let menu_commands=commands.clone();
        MenuEvent::set_event_handler(Some(move|e:MenuEvent|{
            let action=if e.id==quit_id{Action::Quit}else if e.id==open_id{Action::Open}else{return;};
            wake_window(hwnd,action,&menu_ctx,&menu_commands);
        }));
        let icon_ctx=ctx.clone();let icon_commands=commands.clone();
        TrayIconEvent::set_event_handler(Some(move|e:TrayIconEvent|{
            if matches!(e,TrayIconEvent::Click{button:MouseButton::Left,button_state:MouseButtonState::Up,..}|TrayIconEvent::DoubleClick{button:MouseButton::Left,..}){
                wake_window(hwnd,Action::Open,&icon_ctx,&icon_commands);
            }
        }));
        // Second process activation also works without a rendering callback.
        let activation_ctx=ctx.clone();let activation_commands=commands.clone();let data=data.to_path_buf();
        std::thread::spawn(move||{
            while !activation_commands.stopped.load(Ordering::Acquire){
                if take_activation(&data){wake_window(hwnd,Action::Open,&activation_ctx,&activation_commands);}
                std::thread::sleep(std::time::Duration::from_millis(250));
            }
        });
        let (notifications,rx)=std::sync::mpsc::sync_channel::<(String,String)>(32);
        std::thread::spawn(move||{
            let mut registered=false;
            while let Ok((sender,body))=rx.recv(){
                if !registered{registered=register_notifications().is_ok();}
                if registered{if let Err(e)=tauri_winrt_notification::Toast::new("Easy.Local").title(&sender).text1(&body).show(){eprintln!("Интерком notifications: {e}");}}
            }
        });
        Ok(Self { _icon: icon, _open:open, _quit:quit, commands, notifications })
    }
    pub fn notify(&self,sender:&str,body:&str){let _=self.notifications.try_send((sender.to_owned(),body.to_owned()));}
    pub fn poll(&self) -> Option<Action> {self.commands.take()}
}
pub fn autostart(enabled: bool) -> std::io::Result<()> {
    let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    let mut command = std::process::Command::new("reg.exe");
    use std::os::windows::process::CommandExt;
    command.creation_flags(0x08000000);
    if enabled {
        let exe = std::env::current_exe()?;
        command.args(["add", key, "/v", "Easy", "/t", "REG_SZ", "/d"]).arg(format!("\"{}\"", exe.display())).arg("/f");
    } else { command.args(["delete", key, "/v", "Easy", "/f"]); }
    let result = command.output()?;
    if result.status.success() { Ok(()) } else { Err(std::io::Error::other(String::from_utf8_lossy(&result.stderr).into_owned())) }
}

fn register_notifications()->std::io::Result<()>{
    use std::os::windows::process::CommandExt;
    let key=r"HKCU\Software\Classes\AppUserModelId\Easy.Local";
    let icon_dir=std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Easy");
    std::fs::create_dir_all(&icon_dir)?;
    let icon=icon_dir.join("notification-icon.png");
    if let Some(image)=crate::brand::image(){image.save(&icon).map_err(std::io::Error::other)?;}
    for (name,value) in [("DisplayName","Интерком".to_owned()),("IconUri",icon.to_string_lossy().into_owned())]{
        let result=std::process::Command::new("reg.exe").args(["add",key,"/v",name,"/t","REG_SZ","/d",&value,"/f"]).creation_flags(0x08000000).output()?;
        if !result.status.success(){return Err(std::io::Error::other(String::from_utf8_lossy(&result.stderr).into_owned()));}
    }
    Ok(())
}

pub fn single_instance(data:&std::path::Path)->std::io::Result<Option<std::fs::File>>{
    use std::os::windows::fs::OpenOptionsExt;
    std::fs::create_dir_all(data)?;
    match std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).share_mode(0).open(data.join("instance.lock")){
        Ok(file)=>{let _=std::fs::remove_file(data.join("activate.request"));Ok(Some(file))}
        Err(e) if matches!(e.raw_os_error(),Some(32)|Some(33))=>{
            std::fs::write(data.join("activate.request"),b"open")?;Ok(None)
        }
        Err(e)=>Err(e)
    }
}
pub fn take_activation(data:&std::path::Path)->bool{std::fs::remove_file(data.join("activate.request")).is_ok()}
pub fn startup_error(text:&str){
    #[link(name="user32")]
    extern "system"{fn MessageBoxW(hwnd:isize,text:*const u16,caption:*const u16,flags:u32)->i32;}
    let body:Vec<u16>=text.encode_utf16().chain(Some(0)).collect();
    let title:Vec<u16>="Интерком".encode_utf16().chain(Some(0)).collect();
    unsafe{MessageBoxW(0,body.as_ptr(),title.as_ptr(),0x10);}
}

#[cfg(test)]
mod instance_tests{
    use super::*;
    #[test]
    fn quit_takes_priority_over_open(){let c=Commands::default();c.enqueue(Action::Open);c.enqueue(Action::Quit);c.enqueue(Action::Open);assert_eq!(c.take(),Some(Action::Quit));assert_eq!(c.take(),None);c.enqueue(Action::Open);assert_eq!(c.take(),Some(Action::Open));}
    #[test]
    fn second_launch_signals_existing_instance_and_lock_releases(){
        let root=std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let first=single_instance(&root).unwrap().expect("first instance");
        assert!(single_instance(&root).unwrap().is_none());
        assert!(take_activation(&root));
        assert!(!take_activation(&root));
        drop(first);
        drop(single_instance(&root).unwrap().expect("instance after exit"));
        std::fs::remove_dir_all(root).unwrap();
    }
}
