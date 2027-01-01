//! Gives the exe its icon, and its name in Task Manager and the file's properties.

fn main() {
    println!("cargo:rerun-if-changed=assets/echo.ico");
    println!("cargo:rerun-if-changed=build.rs");
    winresource::WindowsResource::new()
        .set_icon_with_id("assets/echo.ico", "1") // window.rs uses this number
        .set("ProductName", "Echo")
        .set("FileDescription", "Echo")
        .compile()
        .expect("the icon cannot be built in; it needs rc.exe from the Windows SDK");
}
