#[path = "../winpanel_resource.rs"]
mod winpanel_resource;

fn main() {
    println!("cargo:rustc-link-arg=/DEPENDENTLOADFLAG:0x800");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        winpanel_resource::embed("WinPanel", "WinPanel Elevation Helper", "rcp-helper");
    }
}
