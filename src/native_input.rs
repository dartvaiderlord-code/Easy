use eframe::egui;
use std::path::Path;
use winit::platform::android::activity::AndroidApp;
pub enum Target { Draft(String), GroupDraft(String), Search, ChatSearch, GroupName, GallerySearch, Name }
pub struct Pending {pub token:String,pub target:Target,pub started:std::time::Instant}
#[derive(serde::Deserialize)]
pub struct ResultText {pub text:Option<String>}
pub fn field(ui:&mut egui::Ui,value:&str,hint:&str,size:[f32;2],app:Option<&AndroidApp>,pending:&mut Option<Pending>,target:Target)->egui::Response {
    let label=if value.is_empty(){hint.to_string()} else {value.chars().take(100).collect()};
    let response=ui.add_sized(size,egui::Button::new(label));
    if response.clicked() && pending.is_none() {
        if let Some(app)=app {
            let token=uuid::Uuid::new_v4().to_string();
            if crate::android_files::edit_text(app,&token,hint,value).is_ok() {
                *pending=Some(Pending{token,target,started:std::time::Instant::now()});
            }
        }
    }
    response
}
pub fn result_path(data:&Path,token:&str)->std::path::PathBuf {data.join("text-results").join(format!("{token}.json"))}
