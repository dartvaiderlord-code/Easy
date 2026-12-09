use super::*;
use jni::{JNIEnv,objects::{JObject,JString}};
use serde_json::{json,Value};

#[derive(serde::Deserialize,Default)]
#[serde(default)]
struct Commands {active:bool,stop:bool,actions:Vec<Value>}
fn row(e:&Easy,peer:&str,index:usize,m:&Message)->Value{
    let content=match &m.content{
        Content::Text(t)=>json!({"kind":"text","text":t}),
        Content::File{name,path,len}=>json!({"kind":match Kind::from_name(name){Kind::Photo=>"photo",Kind::Video=>"video",Kind::Audio=>"audio",Kind::File=>"file"},"name":name,"path":path,"len":len}),
    };
    let progress=m.id.as_ref().and_then(|id|e.file_progress.get(&(peer.to_owned(),id.clone()))).map(|(done,total,_)|if *total==0{100}else{((*done as u128*100/ *total as u128).min(100)) as u32});
    json!({"peer":peer,"index":index,"stamp":message_stamp(m),"mine":m.mine,"time":m.time,"pending":m.pending,"error":m.file_error,"content":content,"progress":progress})
}
fn snapshot(e:&Easy,limit:usize,file_limit:usize,active:bool)->Value{
    let mut keys:Vec<_>=e.chats.keys().collect();
    keys.sort_by_key(|k|(!online(&e.chats[*k]),std::cmp::Reverse(e.chats[*k].messages.last().map(|m|m.time).unwrap_or(0)),e.chats[*k].peer.who.name.to_lowercase()));
    let devices:Vec<_>=keys.into_iter().map(|k|{
        let c=&e.chats[k];json!({"id":k,"name":c.peer.who.name,"icon":e.peer_icon(k,&c.peer.who.name),"online":online(c),"last":c.messages.last().map(|m|m.summary().chars().take(80).collect::<String>()).unwrap_or_default()})
    }).collect();
    let (messages,older,name,connected)=if let Some((id,c))=e.selected.as_ref().and_then(|id|e.chats.get(id).map(|c|(id,c))){
        let start=c.messages.len().saturating_sub(limit);
        (if e.gallery{Vec::new()}else{c.messages.iter().enumerate().skip(start).map(|(i,m)|row(e,id,i,m)).collect::<Vec<_>>()},start>0,c.peer.who.name.clone(),online(c))
    }else{(Vec::new(),false,String::new(),false)};
    let mut files=Vec::new();let mut files_older=false;
    if e.gallery{
        for (peer,c) in e.chats.iter().filter(|(id,_)|e.gallery_peer.as_ref().map_or(true,|p|p==*id)){for (i,m) in c.messages.iter().enumerate(){if matches!(&m.content,Content::File{..}){files.push((m.time,row(e,peer,i,m)));}}}
        files.sort_by_key(|(time,_)|std::cmp::Reverse(*time));files_older=files.len()>file_limit;files.truncate(file_limit);
    }
    let offer=e.offers.front().map(|o|json!({"peer":o.peer.who.name,"name":o.name,"len":o.len}));
    json!({"selected":e.selected,"name":name,"icon":e.selected.as_ref().map(|id|e.peer_icon(id,&name)).unwrap_or(1),"online":connected,"devices":devices,"messages":messages,"older":older,"gallery":e.gallery,"gallery_peer":e.gallery_peer,"files":files.into_iter().map(|(_,r)|r).collect::<Vec<_>>(),"files_older":files_older,"dark":e.dark,"device_name":e.name_edit,"background":e.background,"auto_accept":e.auto_accept,"open_on_click":e.open_on_click,"unlimited":e.unlimited,"limit":e.limit,"status":e.status,"speed":e.speed_result,"offer":offer,"busy":e.pending_file.is_some(),"version":env!("CARGO_PKG_VERSION"),"active":active})
}
fn state_fingerprint(e:&Easy,limit:usize,file_limit:usize)->u64{
    use std::hash::{Hash,Hasher};
    let mut h=std::collections::hash_map::DefaultHasher::new();
    e.selected.hash(&mut h);e.gallery.hash(&mut h);e.gallery_peer.hash(&mut h);e.dark.hash(&mut h);e.name_edit.hash(&mut h);
    e.background.hash(&mut h);e.auto_accept.hash(&mut h);e.open_on_click.hash(&mut h);e.unlimited.hash(&mut h);e.limit.hash(&mut h);file_limit.hash(&mut h);
    e.status.hash(&mut h);e.speed_result.hash(&mut h);e.pending_file.is_some().hash(&mut h);limit.hash(&mut h);
    if let Some(o)=e.offers.front(){o.peer.who.name.hash(&mut h);o.name.hash(&mut h);o.len.hash(&mut h);}
    let mut keys:Vec<_>=e.chats.keys().collect();keys.sort();
    for peer in keys{
        let c=&e.chats[peer];peer.hash(&mut h);c.peer.who.name.hash(&mut h);e.peer_icon(peer,&c.peer.who.name).hash(&mut h);online(c).hash(&mut h);c.messages.len().hash(&mut h);
        if let Some(m)=c.messages.last(){m.time.hash(&mut h);m.summary().chars().take(80).collect::<String>().hash(&mut h);}
        if (e.gallery&&e.gallery_peer.as_ref().map_or(true,|p|p==peer))||e.selected.as_ref()==Some(peer){
            let start=if e.gallery{0}else{c.messages.len().saturating_sub(limit)};
            for m in &c.messages[start..]{
                if e.gallery&&!matches!(m.content,Content::File{..})&&e.selected.as_ref()!=Some(peer){continue;}
                m.id.hash(&mut h);m.time.hash(&mut h);m.mine.hash(&mut h);m.pending.hash(&mut h);m.file_error.hash(&mut h);
                if m.id.is_none(){message_stamp(m).hash(&mut h);}
                if let Some((done,total,_))=m.id.as_ref().and_then(|id|e.file_progress.get(&(peer.clone(),id.clone()))){if *total>0{((*done as u128*100/ *total as u128).min(100)).hash(&mut h);}}
            }
        }
    }
    h.finish()
}
fn message(e:&Easy,a:&Value)->Option<(String,usize,Message)>{
    let peer=a.get("peer")?.as_str()?.to_owned();
    let i=a.get("index")?.as_u64()? as usize;
    let m=e.chats.get(&peer)?.messages.get(i)?;
    if a.get("stamp")?.as_str()?!=message_stamp(m){return None;}
    Some((peer,i,m.clone()))
}
fn act(e:&mut Easy,a:Value,limit:&mut usize,file_limit:&mut usize){
    let op=a["op"].as_str().unwrap_or("");
    let key=a["peer"].as_str().unwrap_or("").to_owned();
    match op{
        "open"=>{if e.chats.contains_key(&key){e.selected=Some(key);e.gallery=false;*limit=100;}},
        "back"=>{e.selected=None;e.gallery=false;*limit=100;},
        "older"=>*limit=(*limit+100).min(100_000),
        "send"=>{
            if e.selected.as_ref()!=Some(&key){return;}
            if let Some(text)=a["text"].as_str(){if !text.trim().is_empty(){e.queue_text(&key,text.to_owned());}}
            let paths=a["paths"].as_array().into_iter().flatten().filter_map(|p|p.as_str()).map(PathBuf::from).filter(|p|p.canonicalize().ok().zip(e.data.join("imports").canonicalize().ok()).map_or(false,|(p,root)|p.starts_with(root))).collect::<Vec<_>>();
            if !paths.is_empty(){e.send_files(&key,paths);}
        },
        "pick"=>{if e.selected.as_ref()==Some(&key){e.pick_android(key);}},
        "voice"=>{if e.selected.as_ref()==Some(&key){e.voice(key);}},
        "gallery"=>{if a["value"].as_bool().unwrap_or(false){let scope=e.selected.clone();e.open_gallery(scope,false);}else{e.gallery=false;if e.gallery_from_home{e.selected=None;}e.gallery_peer=None;}*file_limit=100;},
        "open_files"=>{if e.chats.contains_key(&key){e.selected=Some(key.clone());e.open_gallery(Some(key),true);*file_limit=100;}},
        "file_chat"=>{e.gallery=false;e.gallery_peer=None;*limit=100;},
        "more_files"=>*file_limit=(*file_limit+100).min(100_000),
        "device_icon"=>{e.set_peer_icon(&key,a["value"].as_u64().filter(|v|*v<=3).map(|v|v as u8));},
        "delete_selected"=>{
            let Some(items)=a["items"].as_array() else{return;};
            let mut rows=Vec::new();let mut files=Vec::new();
            for item in items{
                let Some((peer,i,m))=message(e,item) else{e.status="Список изменился. Выберите элементы ещё раз.".into();return;};
                if a["files"].as_bool().unwrap_or(false){if let Content::File{path,..}=m.content{if !files.contains(&path){files.push(path);}}}
                else{rows.push((peer,i,message_stamp(&m)));}
            }
            if !rows.is_empty()||!files.is_empty(){e.delete_local(LocalAction::Batch(rows,files));}
        },
        "delete_chat"=>{if e.chats.contains_key(&key){e.delete_local(LocalAction::Chat(key));}},
        "delete"|"delete_file"|"retry"|"open_file"|"save_file"=>{
            if let Some((peer,i,m))=message(e,&a){
                match op{
                    "delete"=>e.delete_local(LocalAction::Message(peer,i)),
                    "delete_file"=>if let Content::File{path,..}=m.content{e.delete_local(LocalAction::File(path));},
                    "retry"=>{if let Some(m)=e.chats.get_mut(&peer).and_then(|c|c.messages.get_mut(i)){m.file_error=None;}e.save_history();},
                    _=>if let Content::File{name,path,..}=m.content{
                        if op=="save_file"{e.export_android(&name,&path);}
                        else{match Kind::from_name(&name){
                            Kind::Photo=>if let Some(app)=&e.android_app{if let Err(err)=android_files::open_photo(app,&name,&path){e.status=err;}},
                            Kind::Audio|Kind::Video=>e.play_media(name,path),
                            Kind::File=>e.export_android(&name,&path),
                        }}
                    }
                }
            }
        },
        "theme"=>{e.dark=a["value"].as_bool().unwrap_or(e.dark);e.save_settings();},
        "settings"=>{
            if let Some(v)=a["open_on_click"].as_bool(){e.open_on_click=v;}
            if let Some(v)=a["auto_accept"].as_bool(){e.auto_accept=v;if let Some(net)=&e.net{net.set_auto_accept(v);}}
            if let Some(v)=a["background"].as_bool(){if v!=e.background{e.background=v;if let Some(app)=&e.android_app{if let Err(err)=android_files::background(app,v){e.status=err;e.background=false;}}}}
            if let Some(v)=a["unlimited"].as_bool(){e.unlimited=v;}
            if let Some(v)=a["limit"].as_u64(){e.limit=v.clamp(1,10000) as u32;}
            if let Some(name)=a["name"].as_str(){if let Some(net)=&mut e.net{match net.rename(&e.data,name){Ok(())=>e.name_edit=net.who.name.clone(),Err(err)=>e.status=err.to_string()}}}
            e.save_settings();
        },
        "offer"=>{if let Some(o)=e.offers.pop_front(){let _=o.reply.try_send(a["value"].as_bool().unwrap_or(false));}},
        "speed"=>{if let (Some(net),Some(c))=(&e.net,e.chats.get(&key)){if !e.speed_testing&&online(c){e.speed_testing=true;e.speed_result="Измерение…".into();net.speed_test(c.peer.clone());}}},
        "clear_status"=>e.status.clear(),
        _=>{}
    }
}
#[no_mangle]
pub extern "system" fn Java_org_easy_lan_EasyActivity_nativeRun(mut env:JNIEnv,activity:JObject,data:JString){
    std::panic::set_hook(Box::new(|info|android_log(&format!("Rust panic: {info}"))));
    let path:String=match env.get_string(&data){Ok(v)=>v.into(),Err(_)=>return};
    let app=match android_files::AndroidApp::from_java(&mut env,&activity){Ok(v)=>v,Err(err)=>{android_log(&err.to_string());return;}};
    let ctx=egui::Context::default();
    let mut easy=Easy::new_context(&ctx,PathBuf::from(path));
    easy.android_app=Some(app);
    if easy.background{if let Some(app)=&easy.android_app{let _=android_files::background(app,true);}}
    if easy.net.is_some(){android_log("Easy network listener ready");}else{android_log(&format!("Easy network startup failed: {}",easy.status));}
    android_log("Easy UI initialized (native Android; Rust engine)");
    let mut last:Option<u64>=None;let mut limit=100usize;let mut file_limit=100usize;
    loop{
        let commands=match easy.android_app.as_ref().and_then(|app|android_files::read_json::<Commands>(app,"easyNativeCommands").ok()){Some(v)=>v,None=>break};
        if commands.stop{break;}
        for a in commands.actions{act(&mut easy,a,&mut limit,&mut file_limit);}
        if commands.active{
            easy.poll(&ctx);
            easy.poll_android_files();
            let fingerprint=state_fingerprint(&easy,limit,file_limit);
            if Some(fingerprint)!=last{
                let state=snapshot(&easy,limit,file_limit,true).to_string();
                if let Some(app)=&easy.android_app{if android_files::publish(app,&state).is_err(){break;}}
                last=Some(fingerprint);
            }
        }
        std::thread::sleep(Duration::from_millis(if commands.active{120}else{400}));
    }
    android_log("Native engine stopped");
}
