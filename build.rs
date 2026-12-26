//! Embeds the application icon and a manifest (administrator rights, DPI
//! awareness) into the Windows executable.
//!
//! On non-Windows hosts this does nothing, so the source also compiles and its
//! tests run on other systems.

fn main() {
    println!("cargo:rerun-if-changed=assets/app.manifest");
    println!("cargo:rerun-if-changed=assets/icon.ico");

    #[cfg(windows)]
    {
        let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
        if target_os == "windows" && std::env::var("CARGO_FEATURE_NO_RESOURCE").is_err() {
            let mut res = winresource::WindowsResource::new();
            res.set_icon("assets/icon.ico");
            res.set_manifest_file("assets/app.manifest");
            // Build scripts run on the host. If embedding fails (for example because
            // no resource compiler is installed), the application still builds.
            if let Err(err) = res.compile() {
                println!("cargo:warning=could not embed icon/manifest: {err}");
            }
        }
    }
}
