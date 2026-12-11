use std::{env, fs, path::Path};

const NAME: &str = "Philosopher's Stone";
const BIN: &str = "douri-philosophers-stone";
const CRATE: &str = "douri-philosophers-stone-plugin";
const LIB: &str = "douri_philosophers_stone_plugin";

pub fn run(root: &Path) -> Result<(), String> {
    for args in [
        &["build", "--release", "-p", "douri", "--bin", BIN][..],
        &["build", "--release", "-p", CRATE, "--lib"][..],
    ] {
        let status = super::cmd("cargo")
            .args(args)
            .status()
            .map_err(|e| e.to_string())?;
        if !status.success() {
            return Err(format!("cannot build {NAME}: cargo {args:?}: {status}"));
        }
    }
    let target =
        env::var_os("CARGO_TARGET_DIR").map_or_else(|| root.join("target"), |dir| root.join(dir));
    let release = target.join("release");
    let out = target.join("philosophers-stone");
    fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let exe = format!("{BIN}{}", env::consts::EXE_SUFFIX);
    copy(&release.join(&exe), &out.join(exe))?;
    let library = release.join(format!(
        "{}{LIB}{}",
        env::consts::DLL_PREFIX,
        env::consts::DLL_SUFFIX
    ));
    let vst = out.join(format!("{NAME}.vst3"));
    let clap = out.join(format!("{NAME}.clap"));
    if cfg!(target_os = "macos") {
        for (bundle, suffix) in [(&clap, "clap"), (&vst, "vst3")] {
            copy(&library, &bundle.join("Contents/MacOS").join(NAME))?;
            let plist = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
                 <plist version=\"1.0\"><dict>\
                 <key>CFBundleExecutable</key><string>{NAME}</string>\
                 <key>CFBundleIdentifier</key><string>org.douri.alchemist.{suffix}</string>\
                 <key>CFBundlePackageType</key><string>BNDL</string>\
                 <key>CFBundleName</key><string>{NAME}</string>\
                 <key>CFBundleVersion</key><string>1</string>\
                 </dict></plist>\n"
            );
            fs::write(bundle.join("Contents/Info.plist"), plist).map_err(|e| e.to_string())?;
        }
    } else {
        copy(&library, &clap)?;
        let arch = match (env::consts::OS, env::consts::ARCH) {
            ("windows", "aarch64") => "arm64-win".to_owned(),
            ("windows", arch) => format!("{arch}-win"),
            ("linux", arch) => format!("{arch}-linux"),
            (os, _) => return Err(format!("{NAME} plug-in packaging is not supported on {os}")),
        };
        let extension = if cfg!(windows) { "vst3" } else { "so" };
        copy(
            &library,
            &vst.join("Contents")
                .join(arch)
                .join(format!("{NAME}.{extension}")),
        )?;
    }
    for name in ["LICENSE", "THIRD_PARTY_LICENSES.md"] {
        copy(&root.join(name), &out.join(name))?;
    }
    println!("{NAME} application, CLAP and VST3: {}", out.display());
    Ok(())
}

fn copy(source: &Path, target: &Path) -> Result<(), String> {
    let parent = target.parent().ok_or("invalid instrument output path")?;
    fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    fs::copy(source, target)
        .map_err(|e| format!("{} -> {}: {e}", source.display(), target.display()))?;
    Ok(())
}
