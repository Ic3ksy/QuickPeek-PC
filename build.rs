fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "QuickPeek");
        res.set("FileDescription", "QuickPeek - aperçu rapide de fichiers");
        res.compile().expect("échec de l'ajout des ressources Windows");
    }
}
