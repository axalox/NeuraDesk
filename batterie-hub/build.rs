// Ce que le `build.rs` amont fournit au code copié : `BH_VERSION` (lu par `install.rs` via
// `env!`). Le reste (manifeste, icône, clé de signature des mises à jour) ne sert pas ici :
// ce binaire ne se met jamais à jour tout seul.
fn main() {
    let version = std::fs::read_to_string("VERSION").map(|v| v.trim().to_string()).unwrap_or_else(|_| "0".into());
    println!("cargo:rerun-if-changed=VERSION");
    println!("cargo:rustc-env=BH_VERSION={version}");
}
