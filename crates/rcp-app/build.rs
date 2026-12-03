#[path = "../winpanel_resource.rs"]
mod winpanel_resource;

fn main() {
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg=/DEPENDENTLOADFLAG:0x800");
        winpanel_resource::embed(
            "WinPanel",
            "WinPanel Control Panel for Windows 11",
            "rcp-app",
        );
    }
}
