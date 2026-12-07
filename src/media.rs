use std::path::Path;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind { Photo, Video, Audio, File }
impl Kind {
    pub fn from_name(name: &str) -> Self {
        match Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
            "jpg" | "jpeg" | "png" | "gif" => Self::Photo,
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
    if !path.extension().and_then(|e|e.to_str()).map(|e|e.eq_ignore_ascii_case("gif")).unwrap_or(false) {
        return Ok(Preview::Still(image(path,360)?));
    }
    if std::fs::metadata(path)?.len()>32*1024*1024{return Err("GIF too large".into());}
    let mut decoder=image::codecs::gif::GifDecoder::new(std::io::BufReader::new(std::fs::File::open(path)?))?;
    let mut limits=image::Limits::default();
    limits.max_image_width=Some(2048);limits.max_image_height=Some(2048);limits.max_alloc=Some(32*1024*1024);
    decoder.set_limits(limits)?;
    let mut frames:Vec<(image::RgbaImage,u64)>=Vec::new();let mut bytes=0usize;let mut total=0u64;
    for frame in decoder.into_frames(){
        let frame=frame?;
        let (n,d)=frame.delay().numer_denom_ms();
        let delay=(n as u64/d.max(1) as u64).clamp(40,10000);
        let img=image::DynamicImage::ImageRgba8(frame.into_buffer()).thumbnail(240,240).to_rgba8();
        bytes+=img.as_raw().len();total+=delay;
        if bytes>3*1024*1024||frames.len()>=90||total>30000{
            return Ok(Preview::Still(frames.into_iter().next().map(|(img,_)|img).unwrap_or(img)));
        }
        frames.push((img,total));
    }
    match frames.len(){0=>Err("Empty GIF".into()),1=>Ok(Preview::Still(frames.pop().unwrap().0)),_=>Ok(Preview::Animated(frames))}
}
#[cfg(test)]
mod gif_tests{
    use super::*;
    #[test] fn animated_preview(){
        assert_eq!(Kind::from_name("ANIMATION.GIF"),Kind::Photo);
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
