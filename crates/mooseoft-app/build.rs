use cargo_lock::{Lockfile, Package};
use std::{
    env,
    fmt::Write,
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

const INPUTS: &[&str] = &[
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    "apps",
    "crates",
];

fn git(root: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .current_dir(root)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .args(args)
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn revision(root: &Path) -> Option<String> {
    if !root.join(".git").exists() {
        return None;
    }
    let branch = git(root, &["symbolic-ref", "-q", "HEAD"]);
    for name in ["HEAD", "index", "packed-refs"]
        .into_iter()
        .chain(branch.as_deref())
    {
        let path = root.join(git(root, &["rev-parse", "--git-path", name])?);
        if path.exists() {
            println!("cargo::rerun-if-changed={}", path.display());
        } else if branch.as_deref() == Some(name) {
            // A packed branch can acquire a loose ref on the next commit.
            println!("cargo::rerun-if-changed={}", path.parent()?.display());
        }
    }
    let mut revision = git(root, &["rev-parse", "--verify", "HEAD"])?;
    let mut status = vec!["status", "--porcelain", "--untracked-files=normal", "--"];
    status.extend_from_slice(INPUTS);
    if !git(root, &status)?.is_empty() {
        revision.push_str(" (modified)");
    }
    Some(revision)
}

fn build_number() -> String {
    println!("cargo::rerun-if-env-changed=MOOSEOFT_BUILD_NUMBER");
    println!("cargo::rerun-if-env-changed=SOURCE_DATE_EPOCH");
    let number = env::var("MOOSEOFT_BUILD_NUMBER")
        .or_else(|_| env::var("SOURCE_DATE_EPOCH"))
        .unwrap_or_else(|_| {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_secs()
                .to_string()
        });
    assert!(
        number.split('.').count() <= 3
            && number
                .split('.')
                .all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())),
        "the build number must contain one to three dot-separated unsigned integers"
    );
    number
}

fn write_libraries(root: &Path, out: &Path) {
    let lock = Lockfile::load(root.join("Cargo.lock")).expect("read workspace Cargo.lock");
    let package = |name: &str| {
        lock.packages
            .iter()
            .find(|p| p.name.as_str() == name && p.source.is_none())
            .expect("workspace core package in Cargo.lock")
    };
    let mut code = String::from("pub const CORE_COMPONENTS: &[(&str, &str)] = &[\n");
    for name in [
        "mooseoft-app",
        "mooseoft-file",
        "mooseoft-identity",
        "mooseoft-platform",
    ] {
        writeln!(code, "({name:?}, \"{}\"),", package(name).version).unwrap();
    }
    code.push_str("];\npub const LIBRARIES: &[Library] = &[\n");

    // Follow the parent's lockfile edge. The workspace links several versions
    // of some primitives, including X25519 and SHA-2.
    let dependency = |parent: &Package, name: &str| {
        let dep = parent
            .dependencies
            .iter()
            .find(|d| d.name.as_str() == name)
            .unwrap_or_else(|| panic!("{} depends on {name}", parent.name));
        lock.packages
            .iter()
            .find(|p| dep.matches(p) && dep.source == p.source)
            .expect("resolved lockfile dependency")
    };
    let identity = package("mooseoft-identity");
    let hpke = dependency(identity, "hpke");
    let mut libraries = Vec::new();
    for (parent, names) in [
        (
            identity,
            &[
                "age",
                "age-core",
                "bip39",
                "ciborium",
                "coset",
                "aws-lc-rs",
                "hkdf",
                "hpke",
                "sha2",
                "x25519-dalek",
                "zeroize",
            ][..],
        ),
        (dependency(identity, "aws-lc-rs"), &["aws-lc-sys"]),
        (package("mooseoft-platform"), &["scrypt"]),
        (dependency(identity, "age"), &["chacha20poly1305", "scrypt"]),
        (
            hpke,
            &[
                "chacha20poly1305",
                "aes-gcm",
                "p384",
                "ml-kem",
                "x-wing",
                "x25519-dalek",
                "hkdf",
                "sha2",
            ],
        ),
        (package("mooseoft-file"), &["tar"]),
    ] {
        libraries.extend(names.iter().map(|name| dependency(parent, name)));
    }
    let platform = package("mooseoft-platform");
    match env::var("CARGO_CFG_TARGET_OS").unwrap().as_str() {
        "macos" | "linux" => libraries.push(dependency(platform, "keyring")),
        "windows" => libraries.push(dependency(platform, "windows-sys")),
        _ => {}
    }
    libraries.sort_unstable();
    libraries.dedup();
    for lib in libraries {
        let checksum = lib.checksum.as_ref().expect("registry library checksum");
        writeln!(
            code,
            "Library {{ name: \"{}\", version: \"{}\", checksum: \"{checksum}\" }},",
            lib.name, lib.version
        )
        .unwrap();
    }
    code.push_str("];\n");
    fs::write(out.join("libraries.rs"), code).expect("write library inventory");
}

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap();
    for input in INPUTS {
        println!("cargo::rerun-if-changed={}", root.join(input).display());
    }
    write_libraries(root, &PathBuf::from(env::var_os("OUT_DIR").unwrap()));
    let compiler = Command::new(env::var_os("RUSTC").unwrap())
        .arg("--version")
        .output()
        .expect("query rustc");
    assert!(compiler.status.success(), "rustc --version failed");
    println!(
        "cargo::rustc-env=MOOSEOFT_COMPILER={}",
        String::from_utf8(compiler.stdout).unwrap().trim()
    );
    println!(
        "cargo::rustc-env=MOOSEOFT_TARGET={}",
        env::var("TARGET").unwrap()
    );
    println!(
        "cargo::rustc-env=MOOSEOFT_PROFILE={}",
        env::var("PROFILE").unwrap()
    );
    println!("cargo::rustc-env=MOOSEOFT_BUILD_NUMBER={}", build_number());
    println!(
        "cargo::rustc-env=MOOSEOFT_REVISION={}",
        revision(root).as_deref().unwrap_or("Unavailable")
    );
}
