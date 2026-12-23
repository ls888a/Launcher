//! 用 Windows SDK 的 rc.exe 把 app.ico 和 VERSIONINFO 一起编进 exe。
//! 版本号/说明直接跟着 src/main.rs 里的 `const VERSION` 走，改版本不用再动资源脚本。
use std::path::PathBuf;
use std::process::Command;

fn find_rc() -> Option<PathBuf> {
    let kits = PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut best: Option<(u64, PathBuf)> = None;
    for e in std::fs::read_dir(kits).ok()? {
        let Ok(e) = e else { continue };
        let p = e.path().join("x64").join("rc.exe");
        if p.exists() {
            // 版本号越大越新
            let key: u64 = e
                .file_name()
                .to_string_lossy()
                .split('.')
                .filter_map(|s| s.parse::<u64>().ok())
                .fold(0, |a, b| a * 1000 + b);
            if best.as_ref().map(|(k, _)| key > *k).unwrap_or(true) {
                best = Some((key, p));
            }
        }
    }
    best.map(|(_, p)| p)
}

/// 从 src/main.rs 的 `const VERSION: &str = "v0.7.33";` 里取版本号
fn version_str() -> String {
    let src = std::fs::read_to_string("src/main.rs").unwrap_or_default();
    src.split("const VERSION")
        .nth(1)
        .and_then(|s| s.split('"').nth(1))
        .map(|s| s.trim_start_matches('v').to_string())
        .unwrap_or_else(|| "0.0.0".to_string())
}

fn main() {
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=app.ico");
    println!("cargo:rerun-if-changed=src/main.rs");
    let out = std::env::var("OUT_DIR").expect("OUT_DIR");
    let man = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    let res = PathBuf::from(&out).join("app.res");
    let Some(rc) = find_rc() else {
        println!("cargo:warning=rc.exe 没找到，跳过 exe 图标和版本信息");
        return;
    };

    // 版本信息：属性页「详细信息」里那一整套（文件说明/公司/版本/版权/语言…）
    let vs = version_str();
    let mut it = vs.split('.').map(|p| p.parse::<u16>().unwrap_or(0));
    let (v1, v2, v3) = (
        it.next().unwrap_or(0),
        it.next().unwrap_or(0),
        it.next().unwrap_or(0),
    );
    let ico_src = PathBuf::from(&man).join("app.ico");
    // rc.exe 处理不了带中文的绝对路径（会报 file not found: F:\False），
    // 所以先把图标复制到 OUT_DIR，再用相对文件名引用
    let _ = std::fs::copy(&ico_src, PathBuf::from(&out).join("app.ico"));
    let rc_text = format!(
        r#"1 ICON "app.ico"
1 VERSIONINFO
FILEVERSION {v1},{v2},{v3},0
PRODUCTVERSION {v1},{v2},{v3},0
FILEOS 0x40004L
FILETYPE 0x1L
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "080404b0"
    BEGIN
      VALUE "FileDescription", "启动器 Launcher（把手 / 胶囊条 / 菜单 三窗口）"
      VALUE "FileVersion", "{vs}"
      VALUE "ProductVersion", "{vs}"
      VALUE "ProductName", "启动器 Launcher"
      VALUE "InternalName", "launcher-egui"
      VALUE "OriginalFilename", "launcher-egui.exe"
      VALUE "CompanyName", "LS Studio"
      VALUE "LegalCopyright", "LS Studio Copyright (C) 2027"
      VALUE "Comments", "Rust + egui 版启动器；三个 UI 各自独立窗口"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x804, 1200
  END
END
"#,
        v1 = v1,
        v2 = v2,
        v3 = v3,
        vs = vs,
    );
    // rc.exe 读中文最稳的是 UTF-16LE + BOM，所以这里直接按 UTF-16 写出去
    let gen_rc = PathBuf::from(&out).join("app_gen.rc");
    let mut bytes: Vec<u8> = vec![0xFF, 0xFE];
    for u in rc_text.encode_utf16() {
        bytes.extend_from_slice(&u.to_le_bytes());
    }
    if std::fs::write(&gen_rc, bytes).is_err() {
        println!("cargo:warning=写 app_gen.rc 失败");
        return;
    }

    let st = Command::new(rc)
        .current_dir(&out)
        .arg("/nologo")
        .arg(format!("/fo{}", res.display()))
        .arg(&gen_rc)
        .status();
    match st {
        Ok(s) if s.success() => {
            println!("cargo:rustc-link-arg-bin=launcher-egui={}", res.display());
        }
        _ => println!("cargo:warning=rc.exe 编译资源失败"),
    }
}
