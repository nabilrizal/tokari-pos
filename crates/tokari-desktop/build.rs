fn main() {
    slint_build::compile("ui/main.slint").expect("compile ui/main.slint");
    println!("cargo:rerun-if-changed=../../assets/tokari.ico");
    // Gives tokari.exe its icon in Explorer and on shortcuts.
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        winresource::WindowsResource::new()
            .set_icon("../../assets/tokari.ico")
            .set("ProductName", "Tokari POS")
            .set("FileDescription", "Tokari POS")
            .compile()
            .expect("embed the Windows resources");
    }
}
