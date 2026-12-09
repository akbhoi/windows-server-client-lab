//! Embeds a Windows manifest so Lab Manager always starts "as administrator"
//! (it changes Active Directory, Group Policy and DNS, which needs admin rights), and a
//! version resource (file Properties, and so the installer replaces older copies by version).

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        use embed_manifest::manifest::ExecutionLevel;
        let manifest = embed_manifest::new_manifest("SchoolLab.LabManager")
            .requested_execution_level(ExecutionLevel::RequireAdministrator);
        if let Err(err) = embed_manifest::embed_manifest(manifest) {
            panic!("could not embed the Windows manifest: {err}");
        }
        // FileVersion/ProductVersion come from the package version in Cargo.toml.
        let mut resource = winresource::WindowsResource::new();
        resource
            .set("ProductName", "Lab Manager")
            .set("FileDescription", "Lab Manager")
            .set("CompanyName", "Lab Manager");
        if let Err(err) = resource.compile() {
            panic!("could not embed the version resource: {err}");
        }
    }
}
