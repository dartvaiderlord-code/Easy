use eframe::egui;
use tray_icon::{Icon, TrayIcon, TrayIconBuilder, TrayIconEvent, MouseButton, MouseButtonState, menu::{Menu, MenuItem, MenuEvent}};
pub enum Action { Open, Quit }
pub struct Tray { _icon: TrayIcon, open: MenuItem, quit: MenuItem, notifications:std::sync::mpsc::SyncSender<(String,String)> }
impl Tray {
    pub fn new(ctx: &egui::Context) -> Result<Self, Box<dyn std::error::Error>> {
        let menu = Menu::new();
        let open = MenuItem::new("Открыть Easy", true, None);
        let quit = MenuItem::new("Выйти", true, None);
        menu.append(&open)?;
        menu.append(&quit)?;
        let mut rgba = Vec::with_capacity(32 * 32 * 4);
        for y in 0_i32..32 { for x in 0_i32..32 {
            let inside = (x-16)*(x-16) + (y-16)*(y-16) <= 14*14;
            let letter = (x >= 11 && x <= 13 && y >= 8 && y <= 23) ||
                (x >= 11 && x <= 21 && ((8..=10).contains(&y) || (15..=17).contains(&y) || (21..=23).contains(&y)));
            rgba.extend_from_slice(if !inside { &[0,0,0,0] } else if letter { &[255,255,255,255] } else { &[230,189,32,255] });
        }}
        let icon = TrayIconBuilder::new().with_tooltip("Easy · локальная сеть")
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
                if registered{if let Err(e)=winrt_notification::Toast::new("Easy.Local").title(&sender).text1(&body).show(){eprintln!("Дружок notifications: {e}");}}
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
