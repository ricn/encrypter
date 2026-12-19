fn main() {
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
