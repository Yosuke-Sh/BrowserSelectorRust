fn main() {
    slint_build::compile("ui/picker.slint").expect("slint compile failed");

    // Icon + manifest are only embedded when building for Windows.
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../assets/icons/app.ico");
        res.set_manifest_file("app.manifest");
        res.compile().expect("resource compile failed");
    }
}
