//! Gives `tacet.exe` its icon, and its name and version in Windows.

fn main() {
    println!("cargo:rerun-if-changed=assets/tacet.ico");
    let mut resource = winresource::WindowsResource::new();
    resource.set_icon("assets/tacet.ico");
    // Task Manager shows the description as the name.
    resource.set("FileDescription", "Tacet");
    resource.set("ProductName", "Tacet");
    resource.set("LegalCopyright", "Copyright (c) 2026 acityte");
    resource.compile().expect("needs the Windows SDK");
}
