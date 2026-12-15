//! Lab Client runs as the student, without administrator rights: the manifest says so
//! ("asInvoker"), and a version resource lets the startup script see which copy is newer.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        use embed_manifest::manifest::ExecutionLevel;
        let manifest = embed_manifest::new_manifest("SchoolLab.LabClient")
            .requested_execution_level(ExecutionLevel::AsInvoker);
        if let Err(err) = embed_manifest::embed_manifest(manifest) {
            panic!("could not embed the Windows manifest: {err}");
        }
        let mut resource = winresource::WindowsResource::new();
        resource
            .set("ProductName", "Lab Client")
            .set("FileDescription", "Lab Client")
            .set("CompanyName", "Lab Manager");
        if let Err(err) = resource.compile() {
            panic!("could not embed the version resource: {err}");
        }
    }
}
