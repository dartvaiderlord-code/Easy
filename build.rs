fn main(){
    println!("cargo:rerun-if-changed=assets/druzhok.png");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref()==Ok("windows"){
        let png=include_bytes!("assets/druzhok.png");
        let mut ico=vec![0,0,1,0,1,0,128,128,0,0,1,0,32,0];
        ico.extend_from_slice(&(png.len() as u32).to_le_bytes());ico.extend_from_slice(&22u32.to_le_bytes());ico.extend_from_slice(png);
        let path=std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("druzhok.ico");
        std::fs::write(&path,ico).expect("Write application icon");
        winresource::WindowsResource::new().set_icon(path.to_str().unwrap()).set("ProductName","Дружок").set("FileDescription","Дружок — локальный мессенджер").compile().expect("Embed Windows icon");
    }
}
