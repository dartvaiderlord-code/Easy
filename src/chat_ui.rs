use eframe::egui::{self, Color32, Pos2, Stroke, Vec2};
use std::{collections::{HashMap,VecDeque},path::{Path,PathBuf},sync::mpsc};
use crate::media::{self,Kind};
use crate::palette::palette;
const ICON_SIZE: Vec2 = Vec2::new(42.0, 40.0);
pub fn icon(ui:&mut egui::Ui, name:&str, enabled:bool) -> egui::Response {
    let (rect,response)=ui.allocate_exact_size(ICON_SIZE,if enabled {egui::Sense::click()} else {egui::Sense::hover()});
    let p=ui.painter();
    let colors=palette(ui.visuals().dark_mode);
    if name=="send" {
        p.rect_filled(rect.shrink(2.0),12.0,colors.send);
    } else if enabled && (response.hovered() || response.is_pointer_button_down_on()) {
        p.rect_filled(rect.shrink(3.0),10.0,colors.ripple);
    }
    let color=if name=="send" {colors.outgoing_ink} else if enabled {colors.fg} else {colors.muted};
    let c=rect.center();
    let at=|x:f32,y:f32| c+Vec2::new(x,y);
    let stroke=Stroke::new(1.8,color);
    match name {
        "mic" => {
            let mic_stroke=Stroke::new(1.8,color);
            p.rect_stroke(egui::Rect::from_min_max(at(-3.8,-10.5),at(3.8,2.5)),4.0,mic_stroke,egui::StrokeKind::Inside);
            let mut arc=vec![at(-7.0,-2.0),at(-7.0,0.0)];
            for i in 1..=24{let a=std::f32::consts::PI*(1.0-i as f32/24.0);arc.push(at(7.0*a.cos(),7.0*a.sin()));}
            arc.push(at(7.0,-2.0));p.line(arc,mic_stroke);
            p.line_segment([at(0.0,7.0),at(0.0,11.0)],mic_stroke);
            p.line_segment([at(-4.0,11.0),at(4.0,11.0)],mic_stroke);
        },
        "send" => {
            p.line(vec![at(-9.0,-8.0),at(10.0,0.0),at(-9.0,8.0),at(-5.0,0.0),at(-9.0,-8.0)],Stroke::new(2.0,color));p.line_segment([at(-5.0,0.0),at(10.0,0.0)],Stroke::new(1.7,color));
        },
        "settings" => {
            let mut teeth=Vec::with_capacity(32);
            for i in 0..8 {for (fraction,r) in [(-0.5,8.0),(-0.23,11.0),(0.23,11.0),(0.5,8.0)]{let a=(i as f32+fraction)*std::f32::consts::TAU/8.0;teeth.push(c+Vec2::new(a.cos(),a.sin())*r);}}
            p.add(egui::Shape::closed_line(teeth,stroke));p.circle_stroke(c,3.8,stroke);
        },
        "search" => {p.circle_stroke(at(-2.0,-2.0),7.0,stroke);p.line_segment([at(3.0,3.0),at(10.0,10.0)],stroke);},
        "folder" => {p.line(vec![at(-11.0,8.0),at(-11.0,-8.0),at(-3.0,-8.0),at(0.0,-5.0),at(11.0,-5.0),at(11.0,8.0),at(-11.0,8.0)],stroke);},
        "menu" => {for y in [-7.0,0.0,7.0] {p.circle_filled(at(0.0,y),1.8,color);}},
        "back" => {p.line(vec![at(4.0,-9.0),at(-5.0,0.0),at(4.0,9.0)],stroke);},
        "next" => {p.line(vec![at(-4.0,-9.0),at(5.0,0.0),at(-4.0,9.0)],stroke);},
        "close" => {p.line_segment([at(-5.5,-5.5),at(5.5,5.5)],stroke);p.line_segment([at(-5.5,5.5),at(5.5,-5.5)],stroke);},
        _ => {p.line_segment([at(-7.0,0.0),at(7.0,0.0)],stroke);p.line_segment([at(0.0,-7.0),at(0.0,7.0)],stroke);}
    }
    response
}

pub fn mode_icon(ui:&mut egui::Ui,kind:&str,selected:bool)->egui::Response{
    let (r,response)=ui.allocate_exact_size(Vec2::new(32.0,30.0),egui::Sense::click());
    let colors=palette(ui.visuals().dark_mode);
    let bg=if selected {colors.outgoing} else {colors.surface};
    let p=ui.painter();p.rect_filled(r,8.0,bg);
    let color=if selected {colors.outgoing_ink} else {colors.fg};
    let stroke=Stroke::new(1.8,color);let c=r.center();
    if kind=="grid"{for x in [-6.0,6.0]{for y in [-6.0,6.0]{p.rect_stroke(egui::Rect::from_center_size(c+Vec2::new(x,y),Vec2::splat(8.0)),2.0,stroke,egui::StrokeKind::Inside);}}}
    else if kind=="attach"{p.line(vec![c+Vec2::new(-7.0,0.0),c+Vec2::new(7.0,0.0)],stroke);p.line_segment([c+Vec2::new(0.0,-7.0),c+Vec2::new(0.0,7.0)],stroke);}
    else{for y in [-7.0,0.0,7.0]{p.circle_filled(c+Vec2::new(-9.0,y),1.5,color);p.line_segment([c+Vec2::new(-4.0,y),c+Vec2::new(10.0,y)],stroke);}}
    response
}
pub fn pill(ui:&mut egui::Ui,label:&str,selected:bool)->egui::Response{
    let colors=palette(ui.visuals().dark_mode);
    let fill=if selected {colors.outgoing} else {colors.surface};
    ui.add(egui::Button::new(egui::RichText::new(label).size(14.0).color(if selected {colors.outgoing_ink} else {colors.fg})).fill(fill).corner_radius(10).min_size(Vec2::new(44.0,26.0)))
}
pub fn file_tile(ui:&mut egui::Ui,size:Vec2,name:&str){
    let (r,_)=ui.allocate_exact_size(size,egui::Sense::hover());let p=ui.painter();let colors=palette(ui.visuals().dark_mode);
    p.rect_filled(r,10.0,colors.bg);
    let c=r.center();let color=colors.accent;
    let scale=(size.y/100.0).clamp(0.6,1.0);
    let at=|x:f32,y:f32|c+Vec2::new(x,y)*scale;
    p.line(vec![at(-21.0,-35.0),at(8.0,-35.0),at(21.0,-22.0),at(21.0,33.0),at(-21.0,33.0),at(-21.0,-35.0)],Stroke::new(2.0,color));
    p.line(vec![at(8.0,-35.0),at(8.0,-22.0),at(21.0,-22.0)],Stroke::new(2.0,color));
    let ext=Path::new(name).extension().and_then(|s|s.to_str()).unwrap_or("FILE").chars().take(5).collect::<String>().to_uppercase();
    p.text(at(0.0,5.0),egui::Align2::CENTER_CENTER,ext,egui::FontId::proportional(13.0*scale),color);
}

#[cfg(not(target_os="android"))]
pub fn message_response(ui:&mut egui::Ui,id:egui::Id,rect:egui::Rect,text:Option<&egui::Response>)->egui::Response{
    let Some(text)=text else{return ui.interact(rect,id,egui::Sense::click());};
    let inner=text.rect.intersect(rect);
    if !inner.is_positive(){return ui.interact(rect,id,egui::Sense::click());}
    let margins=[
        egui::Rect::from_min_max(rect.min,egui::pos2(rect.max.x,inner.min.y)),
        egui::Rect::from_min_max(egui::pos2(rect.min.x,inner.max.y),rect.max),
        egui::Rect::from_min_max(egui::pos2(rect.min.x,inner.min.y),egui::pos2(inner.min.x,inner.max.y)),
        egui::Rect::from_min_max(egui::pos2(inner.max.x,inner.min.y),egui::pos2(rect.max.x,inner.max.y)),
    ];
    let mut response=text.clone();
    for (i,margin) in margins.into_iter().enumerate(){if margin.is_positive(){
        response=response.union(ui.interact(margin,id.with(i),egui::Sense::click()));
    }}
    response
}
#[derive(Clone,Copy,PartialEq,Eq)]
pub enum Hold { None, Start, Consumed }
#[derive(Clone)]
struct Press { at:Pos2, time:f64, fired:bool }
pub fn hold(ui:&egui::Ui,id:egui::Id,rect:egui::Rect)->Hold{
    let (pressed,down,released,pos,time)=ui.input(|i|(i.pointer.button_pressed(egui::PointerButton::Primary),i.pointer.button_down(egui::PointerButton::Primary),i.pointer.button_released(egui::PointerButton::Primary),i.pointer.interact_pos(),i.time));
    let mut state=ui.ctx().data(|d|d.get_temp::<Press>(id));
    if pressed{state=pos.filter(|p|rect.contains(*p)).map(|at|Press{at,time,fired:false});}
    let mut result=Hold::None;
    if let Some(st)=&mut state{
        if st.fired{result=Hold::Consumed;}
        else if pos.map_or(true,|p|p.distance(st.at)>7.0){state=None;}
        else if (down||released)&&time-st.time>=0.45{st.fired=true;result=Hold::Start;}
        else if down{ui.ctx().request_repaint_after(std::time::Duration::from_millis(40));}
    }
    if released||!down{state=None;}
    ui.ctx().data_mut(|d|{if let Some(st)=state{d.insert_temp(id,st);}else{d.remove::<Press>(id);}});
    result
}
enum Thumb { Loading, Ready(egui::TextureHandle), Animated{texture:egui::TextureHandle,frames:Vec<(image::RgbaImage,u64)>,start:std::time::Instant,index:usize}, Missing }
fn color_image(img:&image::RgbaImage)->egui::ColorImage{egui::ColorImage::from_rgba_unmultiplied([img.width() as usize,img.height() as usize],img.as_raw())}
pub struct InlineCache {
    entries: HashMap<PathBuf,Thumb>, order: VecDeque<PathBuf>,
    tx:mpsc::Sender<(PathBuf,Option<media::Preview>)>, rx:mpsc::Receiver<(PathBuf,Option<media::Preview>)>,
    active:usize,
    animation_delay:Option<std::time::Duration>,
    #[cfg(target_os="android")]
    video_pending:Vec<(PathBuf,PathBuf,std::time::Instant)>,
}
impl InlineCache {
    pub fn new()->Self {let(tx,rx)=mpsc::channel();Self{entries:HashMap::new(),order:VecDeque::new(),tx,rx,active:0,animation_delay:None,#[cfg(target_os="android")] video_pending:Vec::new()}}
    fn insert_result(&mut self,ctx:&egui::Context,path:PathBuf,img:Option<media::Preview>) {
        if !self.entries.contains_key(&path) {return;}
        let v=match img{
            Some(media::Preview::Still(img))=>Thumb::Ready(ctx.load_texture(format!("inline:{}",path.display()),color_image(&img),egui::TextureOptions::LINEAR)),
            Some(media::Preview::Animated(frames))=>{
                #[cfg(target_os="android")]
                crate::android_log(&format!("Animated preview: {} frames, {} ms",frames.len(),frames.last().map(|f|f.1).unwrap_or(0)));
                let texture=ctx.load_texture(format!("gif:{}",path.display()),color_image(&frames[0].0),egui::TextureOptions::LINEAR);
                Thumb::Animated{texture,frames,start:std::time::Instant::now(),index:0}
            },
            None=>Thumb::Missing
        };
        self.entries.insert(path,v);
    }
    pub fn next_animation_delay(&self)->Option<std::time::Duration>{self.animation_delay}
    pub fn poll(&mut self,ctx:&egui::Context) {
        self.animation_delay=None;
        while let Ok((path,img))=self.rx.try_recv() {self.active=self.active.saturating_sub(1);self.insert_result(ctx,path,img);}
        #[cfg(target_os="android")]
        {
            let mut i=0;
            while i<self.video_pending.len() {
                let (_,out,t)=&self.video_pending[i];
                let fail=out.with_extension("fail");
                if out.is_file() || fail.is_file() || t.elapsed()>std::time::Duration::from_secs(60) {
                    let(path,out,_)=self.video_pending.swap_remove(i);
                    let img=media::image(&out,360).ok().map(media::Preview::Still);
                    let _=std::fs::remove_file(&out);let _=std::fs::remove_file(fail);
                    self.active=self.active.saturating_sub(1);self.insert_result(ctx,path,img);
                } else {i+=1;}
            }
        }
    }
    pub fn dimensions(&self,path:&Path,max:f32)->Vec2 {
        let max=max.clamp(40.0,265.0);
        match self.entries.get(path){
            Some(Thumb::Ready(t)|Thumb::Animated{texture:t,..})=>{let s=t.size_vec2();s*(max/s.x).min(300.0/s.y)},
            _=>Vec2::new(max,max*0.68)
        }
    }
    pub fn show(&mut self,ui:&mut egui::Ui,path:&Path,kind:Kind,
        #[cfg(target_os="android")] app:Option<&crate::android_files::AndroidApp>,
        #[cfg(target_os="android")] data:&Path,
    )->(bool,bool,Option<egui::Response>) {
        if !matches!(kind,Kind::Photo|Kind::Video) {return (false,false,None);}
        let size=self.dimensions(path,ui.available_width());
        self.show_sized(ui,path,kind,size,true,#[cfg(target_os="android")] app,#[cfg(target_os="android")] data)
    }
    pub fn show_sized(&mut self,ui:&mut egui::Ui,path:&Path,kind:Kind,size:Vec2,interactive:bool,
        #[cfg(target_os="android")] app:Option<&crate::android_files::AndroidApp>,#[cfg(target_os="android")] data:&Path)->(bool,bool,Option<egui::Response>){
        let (r,response)=ui.allocate_exact_size(size,if interactive{egui::Sense::click()}else{egui::Sense::hover()});
        if !ui.is_rect_visible(r) {return (false,false,None);}
        if !self.entries.contains_key(path) && self.active<2 {
            while self.entries.len()>=24 {
                let Some(old)=self.order.pop_front() else {break;};
                if matches!(self.entries.get(&old),Some(Thumb::Loading)) {self.order.push_back(old);break;}
                self.entries.remove(&old);
            }
            if self.entries.len()<24 {
                let key=path.to_path_buf();
                self.entries.insert(key.clone(),Thumb::Loading);self.order.push_back(key.clone());
                if kind==Kind::Photo {
                    let tx=self.tx.clone();let ctx=ui.ctx().clone();self.active+=1;
                    std::thread::spawn(move||{let img=media::preview(&key).ok();let _=tx.send((key,img));ctx.request_repaint();});
                } else {
                    #[cfg(target_os="android")]
                    {
                        let out=data.join("thumb-work").join(format!("{}.jpg",uuid::Uuid::new_v4()));
                        if let Some(app)=app {
                            if crate::android_files::video_thumb(app,path,&out).is_ok() {
                                self.video_pending.push((key.clone(),out,std::time::Instant::now()));self.active+=1;
                            } else {self.entries.insert(key,Thumb::Missing);}
                        } else {self.entries.insert(key,Thumb::Missing);}
                    }
                    #[cfg(target_os="windows")]
                    {let tx=self.tx.clone();let ctx=ui.ctx().clone();self.active+=1;std::thread::spawn(move||{let img=crate::windows_media::video_thumbnail(&key).map(media::Preview::Still);let _=tx.send((key,img));ctx.request_repaint();});}
                    #[cfg(not(any(target_os="android",target_os="windows")))]
                    {self.entries.insert(key,Thumb::Missing);}
                }
            }
        }
        if let Some(Thumb::Animated{texture,frames,start,index})=self.entries.get_mut(path){
            let total=frames.last().map(|f|f.1).unwrap_or(1).max(1);
            let elapsed=(start.elapsed().as_millis() as u64)%total;
            let next=frames.partition_point(|f|f.1<=elapsed).min(frames.len()-1);
            if *index!=next{texture.set(color_image(&frames[next].0),egui::TextureOptions::LINEAR);*index=next;}
            let delay=std::time::Duration::from_millis((frames[next].1-elapsed).max(8));
            self.animation_delay=Some(self.animation_delay.map_or(delay,|d|d.min(delay)));
            ui.ctx().request_repaint_after(delay);
        }
        let p=ui.painter();
        if let Some(Thumb::Ready(t)|Thumb::Animated{texture:t,..})=self.entries.get(path) {
            let size=t.size_vec2();let factor=(r.width()/size.x).min(r.height()/size.y);
            let dst=egui::Rect::from_center_size(r.center(),size*factor);
            p.image(t.id(),dst,egui::Rect::from_min_max(Pos2::ZERO,Pos2::new(1.0,1.0)),Color32::WHITE);
        } else {
            let colors=palette(ui.visuals().dark_mode);
            p.rect_filled(r,9.0,colors.surface);
            p.text(r.center(),egui::Align2::CENTER_CENTER,if kind==Kind::Video {"Видео"} else {"Фото"},egui::FontId::proportional(14.0),colors.muted);
        }
        if kind==Kind::Video {
            let c=r.center();p.circle_filled(c,21.0,Color32::from_black_alpha(160));
            p.add(egui::Shape::convex_polygon(vec![c+Vec2::new(-6.0,-10.0),c+Vec2::new(11.0,0.0),c+Vec2::new(-6.0,10.0)],Color32::WHITE,Stroke::NONE));
        }
        (response.clicked(),response.secondary_clicked(),Some(response))
    }
}

pub fn device_kind(name:&str)->u8 {
    let n=name.to_lowercase();
    if ["tablet","планшет","ipad","tab "].iter().any(|k|n.contains(k)) {2}
    else if ["laptop","ноут","notebook","macbook"].iter().any(|k|n.contains(k)) {3}
    else if ["android","phone","телефон","iphone","смартфон"].iter().any(|k|n.contains(k)) {0}
    else {1}
}
pub fn device(ui:&mut egui::Ui,name:&str,size:f32) {
    device_with_kind(ui,device_kind(name),size);
}
pub fn device_with_kind(ui:&mut egui::Ui,k:u8,size:f32) -> egui::Response {
    let (r,response)=ui.allocate_exact_size(Vec2::splat(size),egui::Sense::click());
    let p=ui.painter();let center=r.center();let k=k.min(3);let q=size/44.0;
    let colors=palette(ui.visuals().dark_mode);
    p.circle_filled(center,size*0.49,colors.outgoing);
    let stroke=Stroke::new(1.9*q,colors.fg);
    let at=|x:f32,y:f32|center+Vec2::new(x*q,y*q);
    let shape=|w:f32,h:f32|egui::Rect::from_center_size(center,Vec2::new(w*q,h*q));
    match k {
        0|2=>{let (w,h,bar)=if k==0{(12.0,22.0,8.0)}else{(18.0,24.0,9.0)};let z=1.18;let body=shape(w*z,h*z);p.rect_stroke(body,2.5*q,Stroke::new(1.8*q,stroke.color),egui::StrokeKind::Inside);p.line_segment([at(-2.0*z,bar*z),at(2.0*z,bar*z)],Stroke::new(1.6*q,stroke.color));},
        3=>{p.rect_stroke(shape(24.0,17.0),2.0,stroke,egui::StrokeKind::Inside);p.line(vec![at(-12.0,8.5),at(-15.0,12.0),at(15.0,12.0),at(12.0,8.5)],stroke);},
        _=>{p.rect_stroke(egui::Rect::from_center_size(at(0.0,-3.0),Vec2::new(27.0*q,18.0*q)),3.0,stroke,egui::StrokeKind::Inside);p.line_segment([at(0.0,6.0),at(0.0,12.0)],stroke);p.line_segment([at(-7.0,12.0),at(7.0,12.0)],stroke);}
    }
    response
}
pub fn device_row(
    ui: &mut egui::Ui,
    kind: u8,
    name: &str,
    online: bool,
    preview: &str,
) -> (egui::Response, egui::Response) {
    // A zero-height column in a centered row starts halfway down the avatar.
    // Reserve the height of the actual lines before placing any of the three columns.
    let avatar_size: f32 = if cfg!(target_os = "android") { 46.0 } else { 38.0 };
    let (title_height, small_height) = ui.fonts(|fonts| (
        fonts.row_height(&egui::FontId::proportional(15.0)),
        fonts.row_height(&egui::FontId::proportional(12.0)),
    ));
    let status_height = small_height.max(16.0);
    let gap = 1.0;
    let text_height = title_height + gap + status_height
        + if preview.is_empty() { 0.0 } else { gap + small_height };
    ui.spacing_mut().interact_size.y = text_height.max(avatar_size).max(ICON_SIZE.y);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let avatar = device_with_kind(ui, kind, avatar_size)
            .on_hover_text("Изменить иконку устройства");
        let width = (ui.available_width() - ICON_SIZE.x - ui.spacing().item_spacing.x - 2.0).max(0.0);
        ui.allocate_ui_with_layout(
            Vec2::new(width, text_height),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing.y = gap;
                ui.spacing_mut().interact_size.y = status_height;
                ui.add(egui::Label::new(egui::RichText::new(name).size(15.0).strong()).truncate());
                presence(ui, online);
                if !preview.is_empty() {
                    let muted = palette(ui.visuals().dark_mode).muted;
                    ui.add(egui::Label::new(egui::RichText::new(preview).size(12.0).color(muted)).truncate());
                }
            },
        );
        let folder = icon(ui, "folder", true).on_hover_text("Файлы устройства");
        (avatar, folder)
    }).inner
}

pub fn presence(ui:&mut egui::Ui,online:bool) {
    ui.horizontal(|ui|{
        let colors=palette(ui.visuals().dark_mode);
        let color=if online {colors.accent} else {colors.muted};
        let (r,_)=ui.allocate_exact_size(Vec2::splat(8.0),egui::Sense::hover());ui.painter().circle_filled(r.center(),3.4,color);
        ui.label(egui::RichText::new(if online {"В сети"}else{"Не в сети"}).size(12.0).color(color));
    });
}
pub fn time_label(seconds:u64)->String {let m=(seconds/60)%1440;format!("{:02}:{:02}",m/60,m%60)}

pub fn delivery(ui:&mut egui::Ui,pending:bool,color:Color32){let(r,_)=ui.allocate_exact_size(Vec2::new(16.0,12.0),egui::Sense::hover());let p=ui.painter();let c=r.center();let st=Stroke::new(1.4,color);if pending{p.circle_stroke(c,4.5,st);p.line(vec![c+Vec2::new(0.0,-3.0),c,c+Vec2::new(2.0,1.0)],st);}else{for x in [-3.0,3.0]{p.line(vec![c+Vec2::new(x-4.0,0.0),c+Vec2::new(x-1.0,3.0),c+Vec2::new(x+5.0,-4.0)],st);}}}

#[cfg(target_os="android")]
#[derive(Clone,Default)]
pub struct Kinetic {
    offset:f32,max:f32,viewport:Option<egui::Rect>,last:Option<Pos2>,
    sample_time:f64,velocity:f32,fling:bool,dragged:bool,last_tick:f64,travel:f32,
}
#[cfg(target_os="android")]
impl Kinetic {
    pub fn prepare(ui:&egui::Ui,id:egui::Id,reveal:bool)->(Self,Option<f32>){
        let mut st=ui.ctx().data(|d|d.get_temp::<Self>(id).unwrap_or_default());
        let (now,pressed,released,down,pos)=ui.input(|i|(i.time,i.pointer.primary_pressed(),i.pointer.primary_released(),i.pointer.primary_down(),i.pointer.interact_pos()));
        let mut forced=None;
        if reveal{st.fling=false;st.last=None;st.offset=st.max;forced=Some(st.max);}
        if pressed{
            st.fling=false;st.velocity=0.0;st.dragged=false;st.travel=0.0;
            st.last=pos.filter(|p|st.viewport.map_or(false,|r|r.contains(*p)));
            st.sample_time=now;
        }
        if down{
            if let (Some(last),Some(p))=(st.last,pos){
                let dy=last.y-p.y;
                let dt=(now-st.sample_time).clamp(0.008,0.12) as f32;
                if dy.abs()>0.05{
                    st.travel+=dy.abs();
                    if st.travel>5.0{st.dragged=true;}
                    if st.dragged{
                        st.offset=(st.offset+dy).clamp(0.0,st.max);
                        st.velocity=(st.velocity*0.25+dy/dt*0.75).clamp(-4500.0,4500.0);
                        forced=Some(st.offset);
                    }
                    st.last=Some(p);st.sample_time=now;
                }
            }
        }
        if released{
            if st.dragged&&now-st.sample_time<0.20&&st.velocity.abs()>45.0{
                st.fling=true;st.last_tick=now;
            }
            st.last=None;st.dragged=false;
        }
        if st.fling&&!down{
            let dt=(now-st.last_tick).clamp(0.0,0.05) as f32;
            st.last_tick=now;
            st.offset=(st.offset+st.velocity*dt).clamp(0.0,st.max);
            st.velocity*=(-4.2*dt).exp();
            forced=Some(st.offset);
            if st.velocity.abs()<25.0||st.offset<=0.0||st.offset>=st.max{st.fling=false;}
        }
        if st.fling{
            ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new("easy-kinetic-active"),true));
            ui.ctx().request_repaint();
        }
        (st,forced)
    }
    pub fn finish(mut self,ctx:&egui::Context,id:egui::Id,rect:egui::Rect,content_height:f32,offset:f32){
        self.viewport=Some(rect);
        self.max=(content_height-rect.height()).max(0.0);
        self.offset=offset.clamp(0.0,self.max);
        ctx.data_mut(|d|d.insert_temp(id,self));
    }
}

#[cfg(any(target_os="android",test))]
#[derive(Clone,Default)]
pub struct InlineSelection{
    pub message:usize,pub text:String,pub start:usize,pub end:usize,
    pub anchor:Option<Pos2>,pub handles:Option<(Pos2,Pos2)>,pub dragging:Option<bool>,
}
#[cfg(any(target_os="android",test))]
impl InlineSelection{
    pub fn word(text:&str,index:usize,at:usize)->Self{
        let chars:Vec<char>=text.chars().collect();
        let mut a=at.min(chars.len().saturating_sub(1));let mut b=(a+1).min(chars.len());
        let word=|c:char|c.is_alphanumeric()||c=='_';
        if chars.get(a).is_some_and(|c|word(*c)){
            while a>0&&word(chars[a-1]){a-=1;}
            while b<chars.len()&&word(chars[b]){b+=1;}
        }
        Self{message:index,text:text.to_owned(),start:a,end:b,..Default::default()}
    }
    pub fn selected_text(&self)->String{
        let a=self.start.min(self.end);let b=self.start.max(self.end);
        self.text.chars().skip(a).take(b-a).collect()
    }
    pub fn paint(&mut self,ui:&egui::Ui,galley:&egui::Galley,origin:Pos2){
        let range=(self.start.min(self.end),self.start.max(self.end));
        let cursor=|i:usize|galley.pos_from_ccursor(egui::text::CCursor{index:i,prefer_next_row:true}).translate(origin.to_vec2());
        let a=cursor(self.start);let b=cursor(self.end);
        let handles=(a.left_bottom(),b.left_bottom());
        let (pressed,down,released,pos)=ui.input(|i|(i.pointer.primary_pressed(),i.pointer.primary_down(),i.pointer.primary_released(),i.pointer.interact_pos()));
        if pressed{
            if let Some(p)=pos{
                if p.distance(handles.0)<24.0{self.dragging=Some(false);}
                else if p.distance(handles.1)<24.0{self.dragging=Some(true);}
            }
        }
        if down{
            if let (Some(end),Some(p))=(self.dragging,pos){
                let at=galley.cursor_from_pos(p-origin-Vec2::new(0.0,5.0)).ccursor.index;
                if end{self.end=at;}else{self.start=at;}
            }
        }
        if released{self.dragging=None;}
        let (lo,hi)=(self.start.min(self.end),self.start.max(self.end));
        let mut offset=0;
        let tint=if ui.visuals().dark_mode{Color32::from_rgba_unmultiplied(130,205,129,105)}else{Color32::from_rgba_unmultiplied(56,122,67,85)};
        for row in &galley.rows{
            let count=row.char_count_excluding_newline();
            let start=lo.max(offset);let end=hi.min(offset+count);
            if start<end{
                let r=egui::Rect::from_min_max(origin+Vec2::new(row.x_offset(start-offset),row.min_y()),origin+Vec2::new(row.x_offset(end-offset),row.max_y()));
                ui.painter().rect_filled(r,0.0,tint);
            }
            offset+=row.char_count_including_newline();
        }
        let a=cursor(self.start);let b=cursor(self.end);
        let color=if ui.visuals().dark_mode{Color32::from_rgb(157,222,140)}else{Color32::from_rgb(54,130,67)};
        let p=ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground,egui::Id::new("inline-select-handles"))).with_clip_rect(ui.ctx().screen_rect());
        for rect in [a,b]{
            if ui.clip_rect().expand(2.0).contains(rect.left_bottom()){
                p.line_segment([rect.left_top(),rect.left_bottom()+Vec2::new(0.0,5.0)],Stroke::new(2.0,color));
                p.circle_filled(rect.left_bottom()+Vec2::new(0.0,6.0),7.0,color);
            }
        }
        self.handles=Some((a.left_bottom(),b.left_bottom()));
        self.anchor=Some(egui::pos2((a.left()+b.left())/2.0,a.top().min(b.top())));
        let _=range;
    }
}

#[cfg(test)]
mod inline_selection_tests{
    use super::InlineSelection;
    #[test] fn selects_cyrillic_word_by_character_index(){
        let s=InlineSelection::word("Привет, мир!",3,2);
        assert_eq!(s.message,3);
        assert_eq!(s.selected_text(),"Привет");
    }
    #[test] fn selection_handles_can_cross_and_keep_unicode(){
        let mut s=InlineSelection::word("а😀б привет",0,5);
        s.start=3;s.end=1;
        assert_eq!(s.selected_text(),"😀б");
        s.start=0;s.end=s.text.chars().count();
        assert_eq!(s.selected_text(),s.text);
    }
}
