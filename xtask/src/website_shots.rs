use std::collections::HashSet;
use std::env;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use tempfile::{Builder, TempDir};

const DEFAULT_OUT: &str = ".local/verify/website-shots";
const DEFAULT_PROJECT: &str = "/home/triadwoozie/Downloads/untitled.douri";
const USAGE: &str =
    "cargo xtask website-shots [--project PATH] [--out DIR] [--only IDS] [--scale 1|2] [--webp]";

struct Shot {
    id: &'static str,
    file: &'static str,
    size: (u32, u32),
}

const SHOTS: &[Shot] = &[
    shot("hero", "01-hero-workspace", 2560, 1600),
    shot("beat", "02-beat-making-step-sequencer", 2200, 1400),
    shot("sampler", "03-quick-sampler-chop", 1800, 1200),
    shot("alchemist", "04-alchemist-philosophers-stone", 2000, 1300),
    shot("retro", "05-retro-synth-piano-roll", 1800, 1200),
    shot("effects", "06-effects-channel-eq-pedalboard", 2000, 1300),
    shot("browser", "07-sound-library-browser", 1800, 1200),
    shot("stems", "08-intelligence-stem-splitter", 1800, 1200),
    shot("mastering", "09-mastering-assistant-kmeter", 1800, 1200),
    shot("chords", "10-chord-track-session-players", 2200, 1400),
    shot("aria", "11-flex-time-pitch-aria", 2000, 1300),
    shot("loops", "12-live-loops-grid", 2200, 1400),
    shot("mixer", "13-mixer-surround-routing", 2400, 1400),
    shot("alloy", "14-alloy-timeline-sync", 2000, 1300),
];

const fn shot(id: &'static str, file: &'static str, w: u32, h: u32) -> Shot {
    Shot {
        id,
        file,
        size: (w, h),
    }
}

#[derive(Debug)]
struct Options {
    project: Option<PathBuf>,
    out: Option<PathBuf>,
    only: Option<HashSet<String>>,
    scale: u32,
    webp: bool,
}

impl Options {
    fn parse(mut args: impl Iterator<Item = String>) -> Result<Option<Self>, String> {
        let mut opts = Self {
            project: None,
            out: None,
            only: None,
            scale: 2,
            webp: false,
        };
        let mut seen = HashSet::new();
        while let Some(flag) = args.next() {
            if flag == "--help" || flag == "-h" {
                return Ok(None);
            }
            if !seen.insert(flag.clone()) {
                return Err(format!("duplicate option {flag}"));
            }
            let mut value = || {
                args.next()
                    .filter(|v| !v.is_empty() && !v.starts_with("--"))
                    .ok_or_else(|| format!("{flag} requires a value"))
            };
            match flag.as_str() {
                "--project" => opts.project = Some(value()?.into()),
                "--out" => opts.out = Some(value()?.into()),
                "--only" => {
                    let ids = value()?;
                    let mut only = HashSet::new();
                    for id in ids.split(',').map(str::trim) {
                        let Some(shot) = SHOTS.iter().find(|shot| shot.id == id || shot.file == id)
                        else {
                            return Err(format!("unknown shot {id:?}; choose from {}", ids_help()));
                        };
                        only.insert(shot.id.to_owned());
                    }
                    opts.only = Some(only);
                }
                "--scale" => {
                    opts.scale = match value()?.as_str() {
                        "1" => 1,
                        "2" => 2,
                        _ => return Err("--scale must be 1 or 2".into()),
                    };
                }
                "--webp" => opts.webp = true,
                _ => return Err(format!("unknown option {flag}\n{USAGE}")),
            }
        }
        Ok(Some(opts))
    }
}

fn ids_help() -> String {
    SHOTS
        .iter()
        .map(|shot| shot.id)
        .collect::<Vec<_>>()
        .join(", ")
}

fn default_project(path: &Path) -> std::io::Result<Option<PathBuf>> {
    match path.metadata() {
        Ok(_) => return Ok(Some(path.to_owned())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let Some((parent, name)) = path.parent().zip(path.file_name()) else {
        return Ok(None);
    };
    let entries = match parent.read_dir() {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut found = None;
    for entry in entries {
        let entry = entry?;
        if entry.file_name().eq_ignore_ascii_case(name) {
            if found.is_some() {
                return Err(std::io::Error::other(
                    "ambiguous project capitalization; use --project",
                ));
            }
            found = Some(entry.path());
        }
    }
    Ok(found)
}

fn stage_project(source: &Path, run: &Path) -> std::io::Result<PathBuf> {
    if !source.metadata()?.is_file()
        || !source
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("douri"))
    {
        return Err(std::io::Error::other(
            "expected a native .douri project file",
        ));
    }
    let copy = run.join("session.douri");
    fs::copy(source, &copy)?;
    Ok(copy)
}

struct Display {
    child: Child,
    name: String,
    auth: PathBuf,
}

impl Display {
    fn start(run: &Path, width: u32, height: u32) -> Result<Self, String> {
        let auth = run.join("xauthority");
        let mut cookie = [0; 16];
        File::open("/dev/urandom")
            .and_then(|mut f| f.read_exact(&mut cookie))
            .map_err(|e| format!("cannot get an X11 cookie: {e}"))?;
        let mut file = File::create(&auth).map_err(|e| e.to_string())?;
        // FamilyWild with an empty display matches the number assigned by -displayfd.
        file.write_all(&u16::MAX.to_be_bytes())
            .map_err(|e| e.to_string())?;
        for field in [&[][..], &[], b"MIT-MAGIC-COOKIE-1", &cookie] {
            file.write_all(&(field.len() as u16).to_be_bytes())
                .and_then(|()| file.write_all(field))
                .map_err(|e| e.to_string())?;
        }
        let number = run.join("display-number");
        let log = run.join("xvfb.log");
        let server = env::var_os("DOURI_XVFB").unwrap_or_else(|| "Xvfb".into());
        let child = Command::new(server)
            .args(["-displayfd", "1", "-nolisten", "tcp", "-noreset", "-auth"])
            .arg(&auth)
            .args([
                "-screen",
                "0",
                &format!("{width}x{height}x24"),
                "-dpi",
                "96",
            ])
            .stdin(Stdio::null())
            .stdout(File::create(&number).map_err(|e| e.to_string())?)
            .stderr(File::create(&log).map_err(|e| e.to_string())?)
            .spawn()
            .map_err(|e| format!("cannot start Xvfb: {e}; install Xvfb or set DOURI_XVFB"))?;
        let mut display = Self {
            child,
            name: String::new(),
            auth,
        };
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(status) = display.child.try_wait().map_err(|e| e.to_string())? {
                let log = fs::read_to_string(log).map_err(|e| e.to_string())?;
                return Err(format!("Xvfb exited with {status}: {log}"));
            }
            let contents = fs::read_to_string(&number).map_err(|e| e.to_string())?;
            if let Ok(number) = contents.trim().parse::<u16>() {
                display.name = format!(":{number}");
                return Ok(display);
            }
            if Instant::now() >= deadline {
                return Err("Xvfb did not report a ready display".into());
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }
}

impl Drop for Display {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Run {
    tmp: TempDir,
    fixtures: TempDir,
}

impl Run {
    fn new(root: &Path) -> std::io::Result<Self> {
        let tmp = root.join("tmp");
        let fixtures = root.join("fixtures");
        fs::create_dir_all(&tmp)?;
        fs::create_dir_all(&fixtures)?;
        let tmp = Builder::new().prefix("run-").tempdir_in(tmp)?;
        for dir in ["home", "config", "cache", "data", "state", "run"] {
            fs::create_dir(tmp.path().join(dir))?;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(tmp.path().join("run"), fs::Permissions::from_mode(0o700))?;
        }
        Ok(Self {
            tmp,
            fixtures: Builder::new().prefix("run-").tempdir_in(fixtures)?,
        })
    }

    fn env(&self, cmd: &mut Command, display: &Display, scale: u32) {
        let tmp = self.tmp.path();
        cmd.env("DISPLAY", &display.name)
            .env("XAUTHORITY", &display.auth)
            .env("XDG_SESSION_TYPE", "x11")
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("WAYLAND_SOCKET")
            .env("WINIT_X11_SCALE_FACTOR", scale.to_string())
            .env("LIBGL_ALWAYS_SOFTWARE", "1")
            .env("HEADLESS", "1")
            .env("GIO_USE_VFS", "local")
            .env("GSETTINGS_BACKEND", "memory")
            .env(
                "DBUS_SESSION_BUS_ADDRESS",
                format!("unix:path={}/no-bus", tmp.display()),
            )
            .env("PROWAVE_LANG", "en")
            .env("TMPDIR", tmp)
            .env("DOURI_WEBSITE_FIXTURES", self.fixtures.path());
        for (key, dir) in [
            ("HOME", "home"),
            ("XDG_CONFIG_HOME", "config"),
            ("XDG_CACHE_HOME", "cache"),
            ("XDG_DATA_HOME", "data"),
            ("XDG_STATE_HOME", "state"),
            ("XDG_RUNTIME_DIR", "run"),
        ] {
            cmd.env(key, tmp.join(dir));
        }
    }
}

fn open_picture(path: &Path, expected: (u32, u32)) -> Result<image::RgbImage, String> {
    let img = image::open(path)
        .map_err(|e| format!("cannot decode screenshot: {e}"))?
        .into_rgb8();
    if img.dimensions() != expected {
        return Err(format!(
            "got {:?} pixels, expected {expected:?}",
            img.dimensions()
        ));
    }
    let distinct = img
        .pixels()
        .step_by(17)
        .map(|p| p.0.map(|c| c >> 3))
        .collect::<HashSet<_>>();
    if distinct.len() < 24 {
        return Err(format!(
            "screenshot is blank or incomplete ({} distinct colors)",
            distinct.len()
        ));
    }
    Ok(img)
}

pub fn run(root: &Path, args: impl Iterator<Item = String>) -> Result<(), String> {
    let Some(opts) = Options::parse(args)? else {
        println!("{USAGE}\nShot IDs: {}\nDefault project: {DEFAULT_PROJECT}\nDefault output: {DEFAULT_OUT}", ids_help());
        return Ok(());
    };
    if !cfg!(target_os = "linux") {
        return Err("website-shots requires Linux and Xvfb".into());
    }
    let out = opts
        .out
        .map(std::path::absolute)
        .transpose()
        .map_err(|e| e.to_string())?
        .unwrap_or_else(|| root.join(DEFAULT_OUT));
    let run = Run::new(&root.join(DEFAULT_OUT))
        .map_err(|e| format!("cannot create capture workspace: {e}"))?;
    let project = match opts.project {
        Some(path) => Some(std::path::absolute(path).map_err(|e| e.to_string())?),
        None => default_project(Path::new(DEFAULT_PROJECT))
            .map_err(|e| format!("{DEFAULT_PROJECT}: {e}"))?,
    };
    let staged = project
        .as_deref()
        .map(|path| {
            stage_project(path, run.tmp.path())
                .map_err(|e| format!("cannot copy {}: {e}", path.display()))
        })
        .transpose()?;
    if let Some(path) = &project {
        println!("Using a temporary copy of {}", path.display());
    } else {
        println!("Default project not found; using the generated studio session");
    }
    let shots: Vec<&Shot> = SHOTS
        .iter()
        .filter(|s| opts.only.as_ref().is_none_or(|only| only.contains(s.id)))
        .collect();
    let width = shots
        .iter()
        .map(|s| s.size.0)
        .max()
        .ok_or("no shots selected")?
        / 2
        * opts.scale;
    let height = shots
        .iter()
        .map(|s| s.size.1)
        .max()
        .ok_or("no shots selected")?
        / 2
        * opts.scale;
    let display = Display::start(run.tmp.path(), width, height)?;
    let status = super::cmd("cargo")
        .current_dir(root)
        .args(["build", "--release", "--locked", "--bin", "douri"])
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(format!("release build failed: {status}"));
    }
    let build_dir =
        env::var_os("CARGO_TARGET_DIR").map_or_else(|| root.join("target"), |d| root.join(d));
    let binary = build_dir.join("release/douri");
    fs::create_dir_all(&out).map_err(|e| format!("cannot create {}: {e}", out.display()))?;
    for shot in shots {
        let png = Builder::new()
            .suffix(".png")
            .tempfile_in(&out)
            .map_err(|e| e.to_string())?;
        let (w, h) = (shot.size.0 / 2, shot.size.1 / 2);
        let mut app = Command::new(&binary);
        run.env(&mut app, &display, opts.scale);
        app.current_dir(run.tmp.path())
            .env("PROWAVE_SHOT_SCENE", format!("website-{}", shot.id))
            .env("PROWAVE_SHOT_SIZE", format!("{w}x{h}"))
            .arg("--screenshot")
            .arg(png.path());
        if let Some(copy) = &staged {
            app.arg(copy);
        }
        if let Some(base) = project.as_deref().and_then(Path::parent) {
            app.env("DOURI_WEBSITE_SOURCE_DIR", base);
        } else {
            app.env_remove("DOURI_WEBSITE_SOURCE_DIR");
        }
        let result = app
            .output()
            .map_err(|e| format!("{}: cannot start Dōri: {e}", shot.id))?;
        if !result.status.success() {
            return Err(format!(
                "{}: Dōri exited with {}\n{}{}",
                shot.id,
                result.status,
                String::from_utf8_lossy(&result.stdout),
                String::from_utf8_lossy(&result.stderr)
            ));
        }
        let size = (w * opts.scale, h * opts.scale);
        let img = open_picture(png.path(), size).map_err(|e| format!("{}: {e}", shot.id))?;
        if opts.webp {
            let webp = Builder::new()
                .suffix(".webp")
                .tempfile_in(&out)
                .map_err(|e| e.to_string())?;
            img.save(webp.path())
                .map_err(|e| format!("{}: WebP: {e}", shot.id))?;
            webp.persist(out.join(format!("{}.webp", shot.file)))
                .map_err(|e| e.to_string())?;
        }
        let path = out.join(format!("{}.png", shot.file));
        png.persist(&path).map_err(|e| e.to_string())?;
        println!("{}: {}x{} ({})", shot.id, size.0, size.1, path.display());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_and_scale_reject_bad_input() {
        let parse = |values: &[&str]| Options::parse(values.iter().map(|s| (*s).to_owned()));
        let opts = parse(&[
            "--only",
            "hero, 13-mixer-surround-routing,hero",
            "--scale",
            "1",
            "--webp",
        ])
        .unwrap()
        .unwrap();
        assert_eq!(
            opts.only.unwrap(),
            HashSet::from(["hero".into(), "mixer".into()])
        );
        assert_eq!(opts.scale, 1);
        assert!(opts.webp);
        assert!(parse(&["--only", "hero,"]).is_err());
        assert!(parse(&["--scale", "3"]).is_err());
        assert!(parse(&["--project", "--webp"]).is_err());
    }

    #[test]
    fn case_variant_is_copied_and_the_original_is_not_written() {
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("Untitled.douri");
        fs::write(&original, b"source").unwrap();
        let chosen = default_project(&dir.path().join("untitled.douri"))
            .unwrap()
            .unwrap();
        let working = stage_project(&chosen, dir.path()).unwrap();
        fs::write(working, b"working").unwrap();
        assert_eq!(fs::read(original).unwrap(), b"source");
        assert!(default_project(&dir.path().join("missing.douri"))
            .unwrap()
            .is_none());
    }

    #[test]
    fn captures_with_wrong_dimensions_or_a_solid_frame_are_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("frame.png");
        let size = (96, 64);
        let mut frame = image::RgbImage::new(size.0, size.1);
        frame.save(&file).unwrap();
        assert!(open_picture(&file, size).unwrap_err().contains("blank"));
        for (x, y, pixel) in frame.enumerate_pixels_mut() {
            *pixel = image::Rgb([(x * 2) as u8, (y * 3) as u8, 80]);
        }
        frame.save(&file).unwrap();
        assert!(open_picture(&file, (size.0 + 1, size.1)).is_err());
        assert_eq!(open_picture(&file, size).unwrap(), frame);
    }
}
