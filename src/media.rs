use std::path::Path;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind { Photo, Video, Audio, File }
impl Kind {
    pub fn from_name(name: &str) -> Self {
        match Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
            "jpg" | "jpeg" | "png" | "gif" | "webp" => Self::Photo,
            "mp4" | "m4v" | "webm" | "mkv" | "mov" | "avi" | "3gp" => Self::Video,
            "mp3" | "wav" | "m4a" | "aac" | "ogg" | "flac" | "opus" => Self::Audio,
            _ => Self::File,
        }
    }
    pub fn label(self) -> &'static str { match self { Self::Photo => "Фото", Self::Video => "Видео", Self::Audio => "Аудио", Self::File => "Файл" } }
}
pub fn image(path: &Path, max: u32) -> Result<image::RgbaImage, Box<dyn std::error::Error>> {
    if std::fs::metadata(path)?.len() > 32 * 1024 * 1024 { return Err("Изображение слишком большое".into()); }
    let mut reader = image::ImageReader::open(path)?.with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    Ok(reader.decode()?.thumbnail(max, max).to_rgba8())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn categories() {
        assert_eq!(Kind::from_name("PHOTO.JPG"), Kind::Photo);
        assert_eq!(Kind::from_name("voice.m4a"), Kind::Audio);
        assert_eq!(Kind::from_name("movie.mp4"), Kind::Video);
        assert_eq!(Kind::from_name("archive.zip"), Kind::File);
    }
}

pub enum Preview { Still(image::RgbaImage), Animated(Vec<(image::RgbaImage,u64)>) }
pub fn preview(path:&Path)->Result<Preview,Box<dyn std::error::Error>>{
    use image::{AnimationDecoder,ImageDecoder};
    let format=image::ImageReader::open(path)?.with_guessed_format()?.format();
    if std::fs::metadata(path)?.len()>32*1024*1024{return Err("Preview too large".into());}
    let mut limits=image::Limits::default();
    limits.max_image_width=Some(2048);limits.max_image_height=Some(2048);limits.max_alloc=Some(32*1024*1024);
    let input=std::io::BufReader::new(std::fs::File::open(path)?);
    let decoded=match format{
        Some(image::ImageFormat::Gif)=>{
            let mut decoder=image::codecs::gif::GifDecoder::new(input)?;
            decoder.set_limits(limits)?;
            decoder.into_frames()
        },
        Some(image::ImageFormat::WebP)=>{
            let mut decoder=image::codecs::webp::WebPDecoder::new(input)?;
            if !decoder.has_animation(){return Ok(Preview::Still(image(path,360)?));}
            decoder.set_limits(limits)?;
            decoder.into_frames()
        },
        _=>return Ok(Preview::Still(image(path,360)?)),
    };
    const BUDGET:usize=3*1024*1024;
    const MAX_FRAMES:usize=180;
    let mut frames:Vec<(image::RgbaImage,u64)>=Vec::new();
    let mut total=0u64;
    let mut side=240u32;
    let mut stride=1usize;
    let mut bytes=0usize;
    for (i,frame) in decoded.enumerate(){
        let frame=frame?;
        let (n,d)=frame.delay().numer_denom_ms();
        total=total.saturating_add((n as u64/d.max(1) as u64).clamp(20,10000));
        if i%stride!=0{
            if let Some(last)=frames.last_mut(){last.1=total;}
            continue;
        }
        let img=image::DynamicImage::ImageRgba8(frame.into_buffer()).thumbnail(side,side).to_rgba8();
        bytes+=img.as_raw().len();
        frames.push((img,total));
        while bytes>BUDGET&&side>64{
            side=(side*3/4).max(64);
            bytes=0;
            for (img,_) in &mut frames{
                let factor=(side as f32/img.width().max(img.height()).max(1) as f32).min(1.0);
                let w=(img.width() as f32*factor).round().max(1.0) as u32;
                let h=(img.height() as f32*factor).round().max(1.0) as u32;
                *img=image::imageops::thumbnail(img,w,h);
                bytes+=img.as_raw().len();
            }
        }
        if frames.len()>=MAX_FRAMES||bytes>BUDGET{
            // Merge pairs, keeping the first visual frame and both durations.
            let mut reduced=Vec::with_capacity(frames.len()/2+1);
            let mut iter=frames.drain(..);
            while let Some((img,end))=iter.next(){
                let end=iter.next().map(|(_,e)|e).unwrap_or(end);
                reduced.push((img,end));
            }
            drop(iter);
            frames=reduced;
            stride=stride.saturating_mul(2);
            bytes=frames.iter().map(|(img,_)|img.as_raw().len()).sum();
        }
    }
    match frames.len(){0=>Err("Empty GIF".into()),1=>Ok(Preview::Still(frames.pop().unwrap().0)),_=>Ok(Preview::Animated(frames))}
}
#[cfg(test)]
mod gif_tests{
    use super::*;
    #[test] fn long_gif_stays_animated(){
        let p=std::env::temp_dir().join(format!("{}.bin",uuid::Uuid::new_v4()));
        {
            let mut e=image::codecs::gif::GifEncoder::new(std::fs::File::create(&p).unwrap());
            for i in 0..200u16{
                let color=[i as u8,255-i as u8,0,255];
                e.encode_frame(image::Frame::from_parts(image::RgbaImage::from_pixel(128,96,image::Rgba(color)),0,0,image::Delay::from_numer_denom_ms(200,1))).unwrap();
            }
        }
        match preview(&p).unwrap(){
            Preview::Animated(f)=>{
                assert!(f.len()>1&&f.len()<=180);
                assert_eq!(f.last().unwrap().1,40000);
                assert!(f.iter().map(|(img,_)|img.as_raw().len()).sum::<usize>()<=3*1024*1024);
            },
            _=>panic!("long GIF must not become a still image")
        }
        std::fs::remove_file(p).unwrap();
    }
    #[test] fn animated_preview(){
        assert_eq!(Kind::from_name("ANIMATION.GIF"),Kind::Photo);
        assert_eq!(Kind::from_name("ANIMATION.WEBP"),Kind::Photo);
        let p=std::env::temp_dir().join(format!("{}.gif",uuid::Uuid::new_v4()));
        {
            let mut e=image::codecs::gif::GifEncoder::new(std::fs::File::create(&p).unwrap());
            for color in [[255,0,0,255],[0,255,0,255]]{
                e.encode_frame(image::Frame::from_parts(image::RgbaImage::from_pixel(8,8,image::Rgba(color)),0,0,image::Delay::from_numer_denom_ms(100,1))).unwrap();
            }
        }
        match preview(&p).unwrap(){Preview::Animated(f)=>{assert_eq!(f.len(),2);assert_eq!(f[1].1,200);},_=>panic!("expected animated GIF")}
        std::fs::remove_file(p).unwrap();
    }
}
