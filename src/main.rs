#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
fn main() -> eframe::Result<()> {
    #[cfg(not(target_os = "android"))]
    return easy::desktop();
    #[cfg(target_os = "android")]
    Ok(())
}
