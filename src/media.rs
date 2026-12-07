use std::path::Path;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind { Photo, Video, Audio, File }
impl Kind {
    pub fn from_name(name: &str) -> Self {
        match Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
            "jpg" | "jpeg" | "png" => Self::Photo,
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
