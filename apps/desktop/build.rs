fn main() {
    println!("cargo::rerun-if-changed=assets/windows.rc");
    println!("cargo::rerun-if-changed=assets/Mooseoft.ico");
    // embed-resource selects the Windows target, including when cross-compiling.
    embed_resource::compile(
        "assets/windows.rc",
        embed_resource::ParamsIncludeDirs(["assets"]),
    )
    .manifest_required()
    .expect("embed the Mooseoft Windows icon");
}
