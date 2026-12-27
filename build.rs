//! Puts the icon and the program's name into the .exe, where Windows looks for them.
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=assets/icon-rec.ico");
    println!("cargo:rerun-if-changed=assets/icon-mute.ico");
    winresource::WindowsResource::new().set_icon("assets/icon.ico").set_icon_with_id("assets/icon-rec.ico", "2").set_icon_with_id("assets/icon-mute.ico", "3").set("ProductName", "MicRouting").set("FileDescription", "MicRouting").compile().expect("icon");
}
