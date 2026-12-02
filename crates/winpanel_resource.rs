use std::path::{Path, PathBuf};
use std::process::Command;

pub fn embed(product_name: &str, description: &str, binary_name: &str) {
    let manifest_dir = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let workspace = manifest_dir.ancestors().nth(2).unwrap();
    let ico_path = workspace.join("assets/winpanel.ico");
    println!("cargo:rerun-if-changed=../winpanel_resource.rs");
    println!("cargo:rerun-if-changed={}", ico_path.display());

    let out_dir = PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    let rc_path = out_dir.join("winpanel.rc");
    let res_path = out_dir.join("winpanel.res");
    let icon = ico_path
        .to_str()
        .expect("WinPanel icon path must be valid Unicode")
        .replace('\\', "\\\\");
    let resource = format!(
        r#"1 ICON "{icon}"

LANGUAGE 0x09, 0x01

1 VERSIONINFO
FILEVERSION 0,1,0,0
PRODUCTVERSION 0,1,0,0
FILEOS 0x00040004
FILETYPE 0x00000001
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904B0"
        BEGIN
            VALUE "CompanyName", "windows-apps.co.uk"
            VALUE "FileDescription", "{description}"
            VALUE "FileVersion", "0.1.0.0"
            VALUE "InternalName", "{binary_name}"
            VALUE "LegalCopyright", "© 2026 windows-apps.co.uk"
            VALUE "OriginalFilename", "{binary_name}.exe"
            VALUE "ProductName", "{product_name}"
            VALUE "ProductVersion", "0.1.0.0"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x0409, 1200
    END
END
"#
    );
    std::fs::write(&rc_path, resource).expect("failed to write winpanel.rc");

    let rc_exe = find_rc_exe().expect("Windows SDK rc.exe not found");
    let status = Command::new(rc_exe)
        .args(["/nologo", "/c65001", "/fo"])
        .arg(&res_path)
        .arg(&rc_path)
        .status()
        .expect("failed to execute rc.exe");
    assert!(
        status.success(),
        "rc.exe failed to compile {}",
        rc_path.display()
    );
    println!("cargo:rustc-link-arg={}", res_path.display());
}

fn find_rc_exe() -> Option<PathBuf> {
    if Command::new("rc.exe").arg("/?").output().is_ok() {
        return Some(PathBuf::from("rc.exe"));
    }
    let kits = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut versions: Vec<PathBuf> = std::fs::read_dir(kits)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    versions.sort();
    versions
        .into_iter()
        .rev()
        .map(|version| version.join(r"x64\rc.exe"))
        .find(|candidate| candidate.is_file())
}
