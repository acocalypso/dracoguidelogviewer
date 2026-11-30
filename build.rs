fn main() {
    println!("cargo:rerun-if-changed=assets/icon.png");
    #[cfg(windows)]
    {
        let png = include_bytes!("assets/icon.png");
        let mut ico = vec![0,0,1,0,1,0,64,64,0,0,1,0,32,0];
        ico.extend_from_slice(&(png.len() as u32).to_le_bytes());
        ico.extend_from_slice(&22u32.to_le_bytes());
        ico.extend_from_slice(png);
        let path = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("icon.ico");
        std::fs::write(&path, ico).expect("write Windows icon");
        winresource::WindowsResource::new().set_icon(path.to_str().unwrap()).compile().expect("embed Windows icon");
    }
}
