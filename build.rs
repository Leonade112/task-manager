use std::env;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=build.rs");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "windows" {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR not set"));
    let manifest_path = manifest_dir.join("app.manifest");
    assert!(
        manifest_path.exists(),
        "未找到清单文件: {}",
        manifest_path.display()
    );

    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_env == "msvc" {
        // MSVC 链接器原生嵌入清单，无需引入任何第三方 build-dependencies
        // 必须关闭默认 /MANIFESTUAC，避免与 app.manifest 中的 <trustInfo> 冲突
        println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}",
            manifest_path.display()
        );
        println!("cargo:rustc-link-arg-bins=/MANIFESTUAC:NO");

        // Hybrid CRT（微软官方推荐方案）：静态链接 libcmt + libvcruntime 消除 VCRUNTIME140.dll 外部依赖，
        // 同时动态复用 Win10/11 系统内置的 Universal CRT (ucrt.lib) 以保持极小单文件体积
        println!("cargo:rustc-link-arg-bins=/NODEFAULTLIB:msvcrt.lib");
        println!("cargo:rustc-link-arg-bins=/NODEFAULTLIB:vcruntime.lib");
        println!("cargo:rustc-link-arg-bins=/NODEFAULTLIB:libucrt.lib");
        println!("cargo:rustc-link-arg-bins=libcmt.lib");
        println!("cargo:rustc-link-arg-bins=libvcruntime.lib");
        println!("cargo:rustc-link-arg-bins=ucrt.lib");
    } else {
        println!(
            "cargo:warning=当前目标环境为 `{target_env}`，推荐使用 x86_64-pc-windows-msvc 工具链以直接嵌入 app.manifest"
        );
    }
}
