//! The Windows executable's icon and version information (Explorer's
//! Properties, the taskbar): `icon/ssx3-port.ico` (our own drawing,
//! `tools/make_icon.py`) and the package's version. Nothing on other
//! platforms. Needs the Windows SDK's `rc.exe` (with the MSVC toolchain).
fn main() {
    println!("cargo:rerun-if-changed=icon/ssx3-port.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("icon/ssx3-port.ico")
        .set("ProductName", "SSX 3 port")
        .set("FileDescription", "SSX 3 port (plays your own SSX 3 PS2 disc image)")
        .set("InternalName", "ssx3-game")
        .set("OriginalFilename", "ssx3-game.exe")
        .set("Comments", "An unofficial port; not affiliated with or endorsed by Electronic Arts.");
    if let Err(e) = res.compile() {
        // A build without the SDK still works, without the icon.
        println!("cargo:warning=no icon or version information on the exe: {e}");
    }
}
