//! Windows only: embeds Dōri's icon, a complete `VERSIONINFO` block and an `asInvoker`
//! application manifest in `douri.exe`.
//!
//! Explorer, shortcuts, the taskbar and the uninstaller read the string table (publisher,
//! product, version); SmartScreen and Defender read the manifest's trust info to judge
//! whether the program asks for an elevation it does not need. An unsigned EXE with only an
//! icon and no publisher or manifest is what the `Wacatac.B!ml` heuristics flag most often
//! (see `docs/WINDOWS_SIGNING_AND_TESTING.md`).
//!
//! Other targets set their icons at run time (`ViewportBuilder::with_icon`) or through their
//! package files (dist/linux, dist/macos).
use std::path::PathBuf;

const COMPANY: &str = "triadwoozie";
// LLVM RC (used by the MSVC/xwin cross-build) is ASCII-only for a narrow-string block.
// The user-facing name remains Dōri in source and UI; PE resources use this Win32-safe form.
const PRODUCT: &str = "Dori";
const DESCRIPTION: &str = "Dori Digital Audio Workstation";
const COPYRIGHT: &str = "Copyright (C) 2026 triadwoozie. License GPL-3.0-or-later.";

/// The manifest every Win32 window app should ship: `asInvoker`, Windows 10/11 support, per
/// monitor v2 DPI awareness and long paths. Asking for elevation (`requireAdministrator`)
/// or shipping no manifest at all puts a program in the installer heuristics' sights.
fn manifest() -> String {
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".into());
    let base = version.split(['-', '+']).next().unwrap_or("0");
    let mut n = [0u16; 4];
    for (i, part) in base.split('.').take(4).enumerate() {
        n[i] = part.parse().unwrap_or(0);
    }
    let assembly_version = format!("{}.{}.{}.{}", n[0], n[1], n[2], n[3]);
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity type="win32" name="io.github.triadwoozie.douri" version="{assembly_version}" processorArchitecture="amd64"/>
  <description>{description}</description>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}}"/>
      <supportedOS Id="{{1f676c76-80e1-4239-95bb-83d0f6d0da78}}"/>
    </application>
  </compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">permonitorv2,permonitor</dpiAwareness>
      <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
    </windowsSettings>
  </application>
  <dependency>
    <dependentAssembly>
      <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="amd64" publicKeyToken="6595b64144ccf1df" language="*"/>
    </dependentAssembly>
  </dependency>
</assembly>
"#,
        assembly_version = assembly_version,
        description = DESCRIPTION,
    )
}

/// The version's numeric part as four numbers packed the way `VERSIONINFO` wants them. A
/// pre-release suffix (`-alpha.11`) has no place in the numbers; it goes in the strings.
fn packed_version(version: &str) -> (u64, String) {
    let base = version.split(['-', '+']).next().unwrap_or("0");
    let mut n = [0u64; 4];
    for (i, part) in base.split('.').take(4).enumerate() {
        n[i] = part.parse().unwrap_or(0);
    }
    let packed = (n[0] << 48) | (n[1] << 32) | (n[2] << 16) | n[3];
    let pre = version.split_once('-').map(|(_, p)| p.to_string());
    (packed, pre.unwrap_or_default())
}

fn main() {
    println!("cargo:rerun-if-changed=assets/douri.ico");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_default();
    let (packed, pre) = packed_version(&version);
    let text = manifest();

    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/douri.ico")
        .set("ProductName", PRODUCT)
        .set("FileDescription", DESCRIPTION)
        .set("CompanyName", COMPANY)
        .set("LegalCopyright", COPYRIGHT)
        .set("LegalTrademarks", PRODUCT)
        .set("InternalName", "douri")
        .set("OriginalFilename", "douri.exe")
        .set("FileVersion", &version)
        .set("ProductVersion", &version)
        .set(
            "Comments",
            &format!("{PRODUCT} {version}; free software under the GPL-3.0-or-later"),
        )
        .set_version_info(winresource::VersionInfo::FILEVERSION, packed)
        .set_version_info(winresource::VersionInfo::PRODUCTVERSION, packed)
        .set_version_info(winresource::VersionInfo::FILEOS, 0x0004_0004)
        .set_version_info(winresource::VersionInfo::FILETYPE, 1)
        .set_manifest(&text);
    if !pre.is_empty() {
        res.set("SpecialBuild", &pre).set_version_info(
            winresource::VersionInfo::FILEFLAGS,
            winresource::VersionInfo::VS_FF_PRERELEASE,
        );
    }
    // Keep a copy beside the build for the audit: `strings douri.exe` should show it too.
    if let Ok(out) = std::env::var("OUT_DIR") {
        let _ = std::fs::write(PathBuf::from(out).join("douri.exe.manifest"), &text);
    }
    // Fail the build when Windows resource compilation fails so release binaries never ship
    // without icon, VERSIONINFO, and asInvoker manifest. Developers on non-Windows hosts
    // without a resource compiler may opt out explicitly with DOURI_ALLOW_MISSING_WINRES=1.
    if let Err(e) = res.compile() {
        if std::env::var("DOURI_ALLOW_MISSING_WINRES").as_deref() == Ok("1") {
            println!("cargo:warning=DOURI_ALLOW_MISSING_WINRES=1; skipping failed Windows resource embedding: {e}");
        } else {
            panic!("failed to embed Windows icon, version info, and manifest: {e} (set DOURI_ALLOW_MISSING_WINRES=1 to bypass locally)");
        }
    }
}
