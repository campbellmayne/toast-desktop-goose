fn main() {
    println!("cargo:rerun-if-changed=toast.rc");
    println!("cargo:rerun-if-changed=toast.manifest");
    println!("cargo:rerun-if-changed=assets/toast.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("toast.rc", embed_resource::NONE).manifest_required().unwrap();
    }
}
