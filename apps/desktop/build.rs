fn main() {
    #[cfg(target_os = "macos")]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo::rerun-if-changed=src/device_code/camera.m");
        cc::Build::new()
            .file("src/device_code/camera.m")
            .flag("-fobjc-arc")
            .flag("-fblocks")
            .compile("device_camera");
        for framework in ["AVFoundation", "CoreMedia", "Foundation", "Vision"] {
            println!("cargo::rustc-link-lib=framework={framework}");
        }
    }

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    println!("cargo::rerun-if-changed=assets/windows.rc");
    println!("cargo::rerun-if-changed=assets/Mooseoft.ico");
    embed_resource::compile(
        "assets/windows.rc",
        embed_resource::ParamsIncludeDirs(["assets"]),
    )
    .manifest_required()
    .expect("embed the Mooseoft Windows icon");
}
