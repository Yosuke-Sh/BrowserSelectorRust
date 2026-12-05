fn main() {
    // "fluent" = Windows 11 look for the std-widgets used by the settings window.
    let config = slint_build::CompilerConfiguration::new().with_style("fluent".into());
    slint_build::compile_with_config("ui/app.slint", config).expect("slint compile failed");

    // Icon + manifest are only embedded when building for Windows.
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../assets/icons/app.ico");
        res.set_manifest_file("app.manifest");
        // Windows shows FileDescription as the app name (e.g. in "Default apps"); the default
        // would be the crate name "bs-app".
        res.set("FileDescription", "BrowserSelector (Rust)");
        res.set("ProductName", "BrowserSelector (Rust)");
        res.compile().expect("resource compile failed");
    }
}
