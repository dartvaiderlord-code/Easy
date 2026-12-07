use jni::{objects::{JObject, JValue}, JavaVM};
use std::path::PathBuf;
pub struct AndroidApp {pub vm:JavaVM,pub activity:jni::objects::GlobalRef}
impl AndroidApp{
    pub fn from_java(env:&mut jni::JNIEnv<'_>,activity:&JObject<'_>)->jni::errors::Result<Self>{
        Ok(Self{vm:env.get_java_vm()?,activity:env.new_global_ref(activity)?})
    }
}
pub fn read_json<T:serde::de::DeserializeOwned>(app:&AndroidApp,method:&str)->Result<T,String>{
    (||->Result<T,Box<dyn std::error::Error>>{
        let mut env=app.vm.attach_current_thread()?;
        let result=env.call_method(app.activity.as_obj(),method,"()Ljava/lang/String;",&[]);
        if env.exception_check()?{let _=env.exception_describe();env.exception_clear()?;}
        let string=jni::objects::JString::from(result?.l()?);
        let text:String=env.get_string(&string)?.into();
        env.delete_local_ref(string)?;
        Ok(serde_json::from_str(&text)?)
    })().map_err(|e|e.to_string())
}
pub fn publish(app:&AndroidApp,json:&str)->Result<(),String>{call(app,"easyNativeState",&[json])}
#[derive(serde::Deserialize)]
pub struct ResultFile { pub paths: Vec<PathBuf>, pub error: Option<String> }
pub enum Operation { Pick(String), Voice(String), Export }
pub struct Pending { pub token: String, pub operation: Operation, pub started: std::time::Instant }
fn call(app: &AndroidApp, method: &str, values: &[&str]) -> Result<(), String> {
    (|| -> jni::errors::Result<()> {
        // AndroidApp owns the global activity reference for the lifetime of the call.
        let mut env = app.vm.attach_current_thread()?;
        let activity=app.activity.as_obj();
        let strings = values.iter().map(|s| env.new_string(*s).map(JObject::from)).collect::<jni::errors::Result<Vec<_>>>()?;
        let args: Vec<_> = strings.iter().map(JValue::Object).collect();
        let sig = format!("({})V", "Ljava/lang/String;".repeat(values.len()));
        let result = env.call_method(activity, method, sig, &args);
        if env.exception_check()? { let _ = env.exception_describe(); env.exception_clear()?; }
        result?;
        for s in strings { env.delete_local_ref(s)?; }
        Ok(())
    })().map_err(|e| e.to_string())
}
pub fn pick(app: &AndroidApp, peer: String) -> Result<Pending, String> {
    let token = uuid::Uuid::new_v4().to_string();
    call(app, "easyPick", &[&token])?;
    Ok(Pending { token, operation: Operation::Pick(peer), started: std::time::Instant::now() })
}
pub fn export(app: &AndroidApp, name: &str, path: &std::path::Path) -> Result<Pending, String> {
    let token = uuid::Uuid::new_v4().to_string();
    let path = path.to_str().ok_or("Invalid path")?;
    call(app, "easyExport", &[&token, path, name])?;
    Ok(Pending { token, operation: Operation::Export, started: std::time::Instant::now() })
}

pub fn background(app: &AndroidApp, enabled: bool) -> Result<(), String> {
    call(app, "easyBackground", &[if enabled { "1" } else { "0" }])
}

pub fn voice(app: &AndroidApp, peer: String) -> Result<Pending, String> {
    let token = uuid::Uuid::new_v4().to_string();
    call(app, "easyVoice", &[&token])?;
    Ok(Pending { token, operation: Operation::Voice(peer), started: std::time::Instant::now() })
}
pub fn play(app: &AndroidApp, name: &str, path: &std::path::Path, video: bool) -> Result<(), String> {
    call(app, "easyPlay", &[path.to_str().ok_or("Invalid path")?, name, if video { "video" } else { "audio" }])
}

pub fn edit_text(app:&AndroidApp,token:&str,title:&str,text:&str)->Result<(),String> {call(app,"easyEditText",&[token,title,text])}
pub fn video_thumb(app:&AndroidApp,path:&std::path::Path,out:&std::path::Path)->Result<(),String>{
    call(app,"easyVideoThumb",&[path.to_str().ok_or("Invalid path")?,out.to_str().ok_or("Invalid path")?])
}

#[derive(serde::Deserialize,Default)]
#[serde(default)]
pub struct ComposerState {pub key:String,pub text:String,pub send:bool,pub top:i32,pub bottom:i32,pub height:i32,#[serde(rename="composerHeight")] pub composer_height:i32,#[serde(rename="surfaceWidth")] pub surface_width:i32,#[serde(rename="displayWidth")] pub display_width:i32,#[serde(rename="displayHeight")] pub display_height:i32,#[serde(rename="surfaceY")] pub surface_y:i32,#[serde(rename="composerY")] pub composer_y:Option<i32>,pub ime:bool,pub open:bool,pub pick:bool,pub voice:bool,pub attachments:Vec<PathBuf>,pub staged:usize}
pub fn composer_read(app:&AndroidApp)->Result<ComposerState,String>{read_json(app,"easyComposerRead")}
pub fn composer(app:&AndroidApp,key:&str,text:&str,geometry:&str,dark:bool)->Result<(),String>{call(app,"easyComposer",&[key,text,geometry,if dark{"1"}else{"0"}])}
pub fn composer_clear(app:&AndroidApp,key:&str,text:&str)->Result<(),String>{call(app,"easyComposerClear",&[key,text])}

pub fn composer_focus(app:&AndroidApp,key:&str,text:&str)->Result<(),String>{call(app,"easyComposerFocus",&[key,text])}

pub fn open_photo(app:&AndroidApp,name:&str,path:&std::path::Path)->Result<(),String>{call(app,"easyOpenPhoto",&[name,path.to_str().ok_or("Invalid path")?])}
pub fn composer_submit(app:&AndroidApp,key:&str)->Result<(),String>{call(app,"easyComposerSubmit",&[key])}

pub fn copy_text(app:&AndroidApp,text:&str)->Result<(),String>{call(app,"easyCopyText",&[text])}


pub fn stage_files(app:&AndroidApp,key:&str,paths:&[PathBuf])->Result<(),String>{let json=serde_json::to_string(paths).map_err(|e|e.to_string())?;call(app,"easyStageFiles",&[key,&json])}

pub fn notify_incoming(app:&AndroidApp,key:&str,peer:&str,name:&str,body:&str)->Result<(),String>{call(app,"easyNotifyIncoming",&[key,peer,name,body])}
