pub fn image()->Option<image::RgbaImage>{
    image::load_from_memory(include_bytes!("../assets/druzhok.png")).ok().map(|i|i.to_rgba8())
}
pub fn texture(ctx:&eframe::egui::Context)->Option<eframe::egui::TextureHandle>{
    let im=image()?;
    Some(ctx.load_texture("Интерком",eframe::egui::ColorImage::from_rgba_unmultiplied([im.width() as usize,im.height() as usize],im.as_raw()),eframe::egui::TextureOptions::LINEAR))
}
