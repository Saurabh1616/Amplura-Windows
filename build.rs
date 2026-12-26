//! Puts the icon, version and manifest into the exe.
fn main() {
    println!("cargo:rerun-if-changed=amplura.manifest");
    println!("cargo:rerun-if-changed=icon.ico");
    if std::env::var("CARGO_CFG_WINDOWS").is_ok() {
        embed_resource::compile_for(std::path::Path::new("amplura.rc"), ["Amplura"], embed_resource::NONE).manifest_required().unwrap();
    }
}
