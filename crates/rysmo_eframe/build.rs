//! Embed the Windows executable icon in MSVC and MinGW GNU binaries.
fn main() {
    let icon = "../rysmo_app/brand/favicon.ico";
    println!("cargo:rerun-if-changed={icon}");
    println!("cargo:rerun-if-env-changed=WINDRES");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let host = std::env::var("HOST").unwrap_or_default();
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    let target_arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let native_msvc_host = host.contains("windows") && target_env == "msvc";
    let mingw_windres = (target_env == "gnu" && target_arch == "x86_64").then(|| {
        std::env::var_os("WINDRES").unwrap_or_else(|| {
            if host.contains("windows") { "windres".into() } else { "x86_64-w64-mingw32-windres".into() }
        })
    });
    if !native_msvc_host && mingw_windres.is_none() {
        println!("cargo:warning=Windows icon resources require a native Windows SDK or the x86_64 MinGW windres tool.");
        return;
    }

    let out = std::path::PathBuf::from(
        std::env::var_os("OUT_DIR").expect("Cargo must provide OUT_DIR for the Windows resource build"),
    );
    let icon =
        std::path::PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("Cargo manifest directory")).join(icon);
    let rc = out.join("rysmo.rc");
    let res = out.join("rysmo.res");
    std::fs::write(&rc, format!("1 ICON \"{}\"\n", icon.display().to_string().replace('\\', "/")))
        .expect("Could not write the Windows icon resource file");
    let status = if native_msvc_host {
        std::process::Command::new("rc.exe").arg("/nologo").arg("/fo").arg(&res).arg(&rc).status()
    } else {
        std::process::Command::new(mingw_windres.expect("checked above"))
            .arg("--target=pe-x86-64")
            .arg("--input-format=rc")
            .arg("--output-format=coff")
            .arg("-i")
            .arg(&rc)
            .arg("-o")
            .arg(&res)
            .status()
    }
    .expect("Windows resource compiler is required for executable icon embedding");
    assert!(status.success(), "Windows icon resource compilation failed");
    println!("cargo:rustc-link-arg-bin=rysmo={}", res.display());
}
