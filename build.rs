use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=assets");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    // 查找 Windows SDK，资源与程序一起链接，便携版无需额外文件。
    let base =
        PathBuf::from(env::var_os("ProgramFiles(x86)").unwrap()).join(r"Windows Kits\10\bin");
    let rc = fs::read_dir(base)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path().join(r"x64\rc.exe"))
        .filter(|p| p.is_file())
        .max()
        .unwrap_or_else(|| "rc.exe".into());

    let sdk = rc
        .parent()
        .and_then(|p| p.parent())
        .and_then(|p| p.file_name());
    let mut command = Command::new(&rc);
    if let Some(version) = sdk {
        let inc = PathBuf::from(env::var_os("ProgramFiles(x86)").unwrap())
            .join(r"Windows Kits\10\Include")
            .join(version);
        for folder in ["um", "shared", "ucrt"] {
            command.arg("/i").arg(inc.join(folder));
        }
    }
    let res = out.join("stats.res");
    let status = command
        .current_dir("assets")
        .arg("/i")
        .arg(&out)
        .arg("/fo")
        .arg(&res)
        .arg("app.rc")
        .status()
        .expect("需要 Windows SDK 的资源编译器");
    assert!(status.success(), "无法编译图标和对话框");
    println!("cargo:rustc-link-arg={}", res.display());
    println!("cargo:rustc-link-arg=/MANIFEST:NO");
}
