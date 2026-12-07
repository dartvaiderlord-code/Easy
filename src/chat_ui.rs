use eframe::egui::{self, Color32, Pos2, Stroke, Vec2};
use std::{collections::{HashMap,VecDeque},path::{Path,PathBuf},sync::mpsc};
use crate::media::{self,Kind};
pub fn icon(ui:&mut egui::Ui, name:&str, enabled:bool) -> egui::Response {
    let (rect,response)=ui.allocate_exact_size(Vec2::new(42.0,40.0),if enabled {egui::Sense::click()} else {egui::Sense::hover()});
    let v=if !enabled {&ui.visuals().widgets.noninteractive} else {ui.style().interact(&response)};
    let p=ui.painter();
    p.rect_filled(rect,8.0,v.bg_fill);
    let color=v.fg_stroke.color;
    let c=rect.center();
    let at=|x:f32,y:f32| c+Vec2::new(x,y);
    let stroke=Stroke::new(1.8,color);
    match name {
        "mic" => {
            p.rect_stroke(egui::Rect::from_center_size(at(0.0,-3.0),Vec2::new(8.0,14.0)),4.0,stroke,egui::StrokeKind::Inside);
            p.line(vec![at(-8.0,-2.0),at(-8.0,2.0),at(-5.0,6.0),at(0.0,8.0),at(5.0,6.0),at(8.0,2.0),at(8.0,-2.0)],stroke);
            p.line_segment([at(0.0,8.0),at(0.0,12.0)],stroke);
            p.line_segment([at(-4.0,12.0),at(4.0,12.0)],stroke);
        },
        "send" => {
            p.add(egui::Shape::convex_polygon(vec![at(-11.0,-8.0),at(12.0,0.0),at(-11.0,8.0),at(-6.0,0.0)],color,Stroke::NONE));
        },
        "settings" => {
            for i in 0..8 {let a=i as f32*std::f32::consts::TAU/8.0;let d=Vec2::new(a.cos(),a.sin());p.line_segment([c+d*8.0,c+d*11.0],Stroke::new(3.0,color));}
            p.circle_stroke(c,8.0,Stroke::new(2.5,color));p.circle_stroke(c,3.0,stroke);
        },
        "back" => {p.line(vec![at(4.0,-9.0),at(-5.0,0.0),at(4.0,9.0)],stroke);},
        _ => {p.line_segment([at(-7.0,0.0),at(7.0,0.0)],stroke);p.line_segment([at(0.0,-7.0),at(0.0,7.0)],stroke);}
    }
    response
}

enum Thumb { Loading, Ready(egui::TextureHandle), Missing }
pub struct InlineCache {
    entries: HashMap<PathBuf,Thumb>, order: VecDeque<PathBuf>,
    tx:mpsc::Sender<(PathBuf,Option<image::RgbaImage>)>, rx:mpsc::Receiver<(PathBuf,Option<image::RgbaImage>)>,
    active:usize,
    #[cfg(target_os="android")]
    video_pending:Vec<(PathBuf,PathBuf,std::time::Instant)>,
}
impl InlineCache {
    pub fn new()->Self {let(tx,rx)=mpsc::channel();Self{entries:HashMap::new(),order:VecDeque::new(),tx,rx,active:0,#[cfg(target_os="android")] video_pending:Vec::new()}}
    fn insert_result(&mut self,ctx:&egui::Context,path:PathBuf,img:Option<image::RgbaImage>) {
        if !self.entries.contains_key(&path) {return;}
        let v=img.map(|img| Thumb::Ready(ctx.load_texture(format!("inline:{}",path.display()),egui::ColorImage::from_rgba_unmultiplied([img.width() as usize,img.height() as usize],img.as_raw()),egui::TextureOptions::LINEAR))).unwrap_or(Thumb::Missing);
        self.entries.insert(path,v);
    }
    pub fn poll(&mut self,ctx:&egui::Context) {
        while let Ok((path,img))=self.rx.try_recv() {self.active=self.active.saturating_sub(1);self.insert_result(ctx,path,img);}
        #[cfg(target_os="android")]
        {
            let mut i=0;
            while i<self.video_pending.len() {
                let (_,out,t)=&self.video_pending[i];
                let fail=out.with_extension("fail");
                if out.is_file() || fail.is_file() || t.elapsed()>std::time::Duration::from_secs(60) {
                    let(path,out,_)=self.video_pending.swap_remove(i);
                    let img=media::image(&out,360).ok();
                    let _=std::fs::remove_file(&out);let _=std::fs::remove_file(fail);
                    self.active=self.active.saturating_sub(1);self.insert_result(ctx,path,img);
                } else {i+=1;}
            }
        }
    }
    pub fn show(&mut self,ui:&mut egui::Ui,path:&Path,kind:Kind,
        #[cfg(target_os="android")] app:Option<&winit::platform::android::activity::AndroidApp>,
        #[cfg(target_os="android")] data:&Path,
    )->bool {
        if !matches!(kind,Kind::Photo|Kind::Video) {return false;}
        let width=ui.available_width().clamp(72.0,250.0);
        let (r,response)=ui.allocate_exact_size(Vec2::new(width,width*0.68),egui::Sense::click());
        if !ui.is_rect_visible(r) {return response.clicked();}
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
                    let tx=self.tx.clone();self.active+=1;
                    std::thread::spawn(move||{let img=media::image(&key,360).ok();let _=tx.send((key,img));});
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
                    #[cfg(not(target_os="android"))]
                    {self.entries.insert(key,Thumb::Missing);}
                }
            }
        }
        let p=ui.painter();p.rect_filled(r,9.0,Color32::from_rgb(35,42,50));
        if let Some(Thumb::Ready(t))=self.entries.get(path) {
            let size=t.size_vec2();let factor=(r.width()/size.x).min(r.height()/size.y);
            let dst=egui::Rect::from_center_size(r.center(),size*factor);
            p.image(t.id(),dst,egui::Rect::from_min_max(Pos2::ZERO,Pos2::new(1.0,1.0)),Color32::WHITE);
        } else {
            p.text(r.center(),egui::Align2::CENTER_CENTER,if kind==Kind::Video {"Видео"} else {"Фото"},egui::FontId::proportional(14.0),Color32::LIGHT_GRAY);
        }
        if kind==Kind::Video {
            let c=r.center();p.circle_filled(c,21.0,Color32::from_black_alpha(160));
            p.add(egui::Shape::convex_polygon(vec![c+Vec2::new(-6.0,-10.0),c+Vec2::new(11.0,0.0),c+Vec2::new(-6.0,10.0)],Color32::WHITE,Stroke::NONE));
        }
        response.clicked()
    }
}
