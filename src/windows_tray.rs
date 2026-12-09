use eframe::egui;
use tray_icon::{Icon, TrayIcon, TrayIconBuilder, TrayIconEvent, MouseButton, MouseButtonState, menu::{Menu, MenuItem, MenuEvent}};
pub enum Action { Open, Quit }
pub struct Tray { _icon: TrayIcon, open: MenuItem, quit: MenuItem, notifications:std::sync::mpsc::SyncSender<(String,String)> }
impl Tray {
    pub fn new(ctx: &egui::Context) -> Result<Self, Box<dyn std::error::Error>> {
        let menu = Menu::new();
        let open = MenuItem::new("Открыть Дружок", true, None);
        let quit = MenuItem::new("Выйти", true, None);
        menu.append(&open)?;
        menu.append(&quit)?;
        let rgba=crate::brand::image().map(|im|image::imageops::resize(&im,32,32,image::imageops::FilterType::Lanczos3).into_raw()).unwrap_or_else(||vec![0;32*32*4]);
        let icon = TrayIconBuilder::new().with_tooltip("Дружок · локальная сеть")
            .with_icon(Icon::from_rgba(rgba, 32, 32)?).with_menu(Box::new(menu))
            .with_menu_on_left_click(false).build()?;
        // Poll the standard event channels in the regular repaint loop.
        // The tray also remains visible while the main window is open.
        let _ = ctx;
        let (notifications,rx)=std::sync::mpsc::sync_channel::<(String,String)>(32);
        std::thread::spawn(move||{
            let mut registered=false;
            while let Ok((sender,body))=rx.recv(){
                if !registered{registered=register_notifications().is_ok();}
                if registered{if let Err(e)=tauri_winrt_notification::Toast::new("Easy.Local").title(&sender).text1(&body).show(){eprintln!("Дружок notifications: {e}");}}
            }
        });
        Ok(Self { _icon: icon, open, quit, notifications })
    }
    pub fn notify(&self,sender:&str,body:&str){let _=self.notifications.try_send((sender.to_owned(),body.to_owned()));}
    pub fn poll(&self) -> Option<Action> {
        let mut action = None;
        while let Ok(e) = MenuEvent::receiver().try_recv() {
            if &e.id == self.quit.id() { return Some(Action::Quit); }
            if &e.id == self.open.id() { action = Some(Action::Open); }
        }
        while let Ok(e) = TrayIconEvent::receiver().try_recv() {
            if matches!(e, TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. }) { action = Some(Action::Open); }
        }
        action
    }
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
    for (name,value) in [("DisplayName","Дружок".to_owned()),("IconUri",icon.to_string_lossy().into_owned())]{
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
    let title:Vec<u16>="Дружок".encode_utf16().chain(Some(0)).collect();
    unsafe{MessageBoxW(0,body.as_ptr(),title.as_ptr(),0x10);}
}

#[cfg(test)]
mod instance_tests{
    use super::*;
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
