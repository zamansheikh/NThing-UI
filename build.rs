//! Puts the icon, version and Windows manifest inside the .exe.

const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security><requestedPrivileges><requestedExecutionLevel level="asInvoker" uiAccess="false"/></requestedPrivileges></security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application><supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/></application>
  </compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    </windowsSettings>
  </application>
  <dependency><dependentAssembly>
    <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
  </dependentAssembly></dependency>
</assembly>"#;

/// The city search window. Written with plain numbers instead of names, so it
/// needs no Windows header files. The ids match src/win/dialogs.rs.
const DIALOGS: &str = r#"
200 DIALOGEX 0, 0, 230, 148
STYLE 0x80C80AC8
CAPTION "City for weather and holidays"
FONT 9, "Segoe UI"
BEGIN
    LTEXT "&City name:", -1, 8, 8, 214, 10
    EDITTEXT 201, 8, 19, 214, 14, 0x80
    LISTBOX 202, 8, 39, 214, 58, 0x210101
    LTEXT "", 203, 8, 102, 214, 20
    LTEXT "Weather by Open-Meteo.com", -1, 8, 124, 102, 20
    DEFPUSHBUTTON "Search", 1, 114, 126, 52, 14
    PUSHBUTTON "Cancel", 2, 170, 126, 52, 14
END
"#;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/app.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    winresource::WindowsResource::new()
        .set_icon("assets/app.ico")
        .set("ProductName", "NThing UI")
        .set("FileDescription", "NThing UI")
        .set("LegalCopyright", "Copyright (c) 2026 Zaman Sheikh. MIT License.")
        .set_manifest(MANIFEST)
        .append_rc_content(DIALOGS)
        .compile()
        .expect("could not compile the Windows resources");
}
