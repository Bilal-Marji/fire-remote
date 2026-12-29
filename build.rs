fn main() {
    println!("cargo:rerun-if-changed=assets");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut r = winresource::WindowsResource::new();
        r.set_icon("assets/icon.ico").set_manifest_file("assets/app.manifest").set("FileDescription", "Fire Remote").set("ProductName", "Fire Remote");
        r.compile().expect("could not add the icon and manifest (is the Windows SDK installed?)");
    }
}
