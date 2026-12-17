//! Replaces the running EDInburgh.app by the one in the disk image of a release.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail, ensure};
use semver::Version;
use sha2::{Digest, Sha256};
use tempfile::TempDir;

use super::{Activity, Package, RELEASES, Release, agent};

/// Notarized, and signed with the Developer ID of digris ag: not only the download has to be right.
const REQUIREMENT: &str = r#"=anchor apple generic
    and certificate 1[field.1.2.840.113635.100.6.2.6]
    and certificate leaf[field.1.2.840.113635.100.6.1.13]
    and certificate leaf[subject.OU] = "236JDQVAKF"
    and identifier "ch.digris.edinburgh"
    and notarized"#;

pub fn package(release: &Release) -> Option<&Package> {
    let name = format!("EDInburgh-{}-macos.dmg", release.version);
    let downloads = format!("{RELEASES}/download/");
    let mut packages = release.packages.iter();
    packages.find(|p| p.name == name && p.url.starts_with(&downloads) && p.digest.is_some())
}

/// The running app. None for `cargo run`, and if its folder cannot be changed, e.g. when it was
/// started from the disk image.
pub fn replaceable() -> Option<PathBuf> {
    let program = std::env::current_exe().ok()?.canonicalize().ok()?;
    let app = bundle(&program)?;
    staging(app).ok()?;
    Some(app.to_owned())
}

fn bundle(program: &Path) -> Option<&Path> {
    let app = program.ancestors().nth(3)?;
    let inside = program.strip_prefix(app).ok()?;
    let is_app = app.extension().is_some_and(|e| e == "app");
    (is_app && inside.starts_with("Contents/MacOS")).then_some(app)
}

/// Beside the app, as only a rename within the volume replaces it at once.
fn staging(app: &Path) -> Result<TempDir> {
    let folder = app.parent().context("no folder")?;
    let staging = tempfile::Builder::new()
        .prefix(".EDInburgh-update-")
        .tempdir_in(folder)?;
    Ok(staging)
}

pub fn install(release: &Release, report: impl Fn(Activity)) -> Result<()> {
    let app = replaceable().context("the app cannot be replaced")?;
    let package = package(release).context("no package for macOS")?;
    let folder = tempfile::tempdir()?;
    let image = folder.path().join("EDInburgh.dmg");
    download(package, &image, &report).context("download")?;
    report(Activity::Installing);
    replace(&app, &image, &release.version)?;
    restart(&app)
}

fn download(package: &Package, file: &Path, report: impl Fn(Activity)) -> Result<()> {
    let mut response = agent().get(&package.url).call()?;
    // one more than expected would change the checksum
    let mut body = response.body_mut().as_reader().take(package.size + 1);
    let mut file = File::create(file)?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 64 * 1024];
    let (mut received, mut percent) = (0, 0);
    loop {
        let n = body.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        file.write_all(&buffer[..n])?;
        hash.update(&buffer[..n]);
        received += n as u64;
        let reached = received * 100 / package.size.max(1);
        if reached > percent {
            percent = reached;
            report(Activity::Downloading(percent as f32 / 100.0));
        }
    }
    let digest: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    let expected = package.digest.as_deref();
    ensure!(
        expected == Some(&format!("sha256:{digest}")),
        "wrong checksum"
    );
    Ok(())
}

/// Nothing is changed before the new app has passed all checks.
fn replace(app: &Path, image: &Path, version: &Version) -> Result<()> {
    let staging = staging(app)?;
    let new = staging.path().join("EDInburgh.app");
    {
        let mounted = Mounted::new(image)?;
        let source = mounted.0.path().join("EDInburgh.app");
        run(Command::new("/usr/bin/ditto").arg(source).arg(&new))?;
    }
    run(Command::new("/usr/bin/codesign")
        .args(["--verify", "--strict", "--deep", "--check-notarization"])
        .args(["-R", REQUIREMENT])
        .arg(&new))
    .context("not signed by digris")?;
    // runs on this computer, and is not an older one
    let started = run(Command::new(new.join("Contents/MacOS/edinburgh-app")).arg("--version"))?;
    let found = started.split_whitespace().last();
    ensure!(
        found == Some(&version.to_string()),
        "the package has another version"
    );
    swap(app, &new, staging)
}

fn swap(app: &Path, new: &Path, staging: TempDir) -> Result<()> {
    let old = staging.path().join("old.app");
    fs::rename(app, &old).context("the app cannot be replaced")?;
    if let Err(error) = fs::rename(new, app) {
        if fs::rename(&old, app).is_err() {
            // do not delete the only copy
            let kept = staging.keep();
            bail!("{error}. The app is now in {}", kept.display());
        }
        return Err(error).context("the app cannot be replaced");
    }
    Ok(())
}

/// Opens the app again after this process has ended, as the settings are saved at the end.
fn restart(app: &Path) -> Result<()> {
    const SCRIPT: &str = r#"while kill -0 "$1" 2>/dev/null; do sleep 0.2; done
        sleep 0.5; exec /usr/bin/open "$2""#;
    Command::new("/bin/sh")
        .args(["-c", SCRIPT, "sh", &std::process::id().to_string()])
        .arg(app)
        .process_group(0)
        .spawn()?;
    Ok(())
}

fn run(command: &mut Command) -> Result<String> {
    let output = command.output()?;
    if !output.status.success() {
        let program = Path::new(command.get_program()).file_name();
        let program = program.unwrap_or_default().display();
        bail!(
            "{program}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// A disk image, not visible in the Finder.
struct Mounted(TempDir);

impl Mounted {
    fn new(image: &Path) -> Result<Self> {
        let folder = tempfile::tempdir()?;
        run(Command::new("/usr/bin/hdiutil")
            .args(["attach", "-quiet", "-nobrowse", "-readonly", "-noautoopen"])
            .arg("-mountpoint")
            .arg(folder.path())
            .arg(image))?;
        Ok(Self(folder))
    }
}

impl Drop for Mounted {
    fn drop(&mut self) {
        let detached = run(Command::new("/usr/bin/hdiutil")
            .args(["detach", "-quiet", "-force"])
            .arg(self.0.path()));
        if let Err(error) = detached {
            tracing::warn!("The disk image is still mounted: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(folder: &Path, content: &str) -> PathBuf {
        let app = folder.join("EDInburgh.app");
        fs::create_dir_all(&app).unwrap();
        fs::write(app.join("version"), content).unwrap();
        app
    }

    fn content(app: &Path) -> String {
        fs::read_to_string(app.join("version")).unwrap()
    }

    #[test]
    fn finds_the_app_of_the_program() {
        let found = |program| bundle(Path::new(program)).map(|app| app.to_str().unwrap());
        let program = "/Applications/EDInburgh.app/Contents/MacOS/edinburgh-app";
        assert_eq!(found(program), Some("/Applications/EDInburgh.app"));
        assert_eq!(found("/code/target/release/edinburgh-app"), None);
        assert_eq!(found("/edinburgh-app"), None);
    }

    #[test]
    fn takes_only_the_image_of_this_repository() {
        let package = |name: &str, url: &str, digest: Option<&str>| {
            let packages = vec![Package {
                name: name.into(),
                url: url.into(),
                size: 1,
                digest: digest.map(Into::into),
            }];
            let release = Release {
                version: Version::new(2027, 1, 5),
                page: String::new(),
                packages,
            };
            super::package(&release).is_some()
        };
        let name = "EDInburgh-2027.1.5-macos.dmg";
        let url = format!("{RELEASES}/download/v2027.1.5/{name}");
        let digest = Some("sha256:00");
        assert!(package(name, &url, digest));
        assert!(!package(name, &url, None));
        assert!(!package(name, "https://example.org/a.dmg", digest));
        assert!(!package("EDInburgh-2027.1.4-macos.dmg", &url, digest));
    }

    #[test]
    fn swaps_the_apps_and_leaves_nothing_behind() {
        let folder = tempfile::tempdir().unwrap();
        let old = app(folder.path(), "old");
        let staging = staging(&old).unwrap();
        let new = app(staging.path(), "new");
        swap(&old, &new, staging).unwrap();
        assert_eq!(content(&old), "new");
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
    }

    #[test]
    fn keeps_the_app_if_the_new_one_cannot_be_moved() {
        let folder = tempfile::tempdir().unwrap();
        let old = app(folder.path(), "old");
        let staging = staging(&old).unwrap();
        let missing = staging.path().join("missing.app");
        assert!(swap(&old, &missing, staging).is_err());
        assert_eq!(content(&old), "old");
    }

    /// EDI_DMG: a notarized image, EDI_DMG_VERSION: its version
    #[test]
    #[ignore = "needs a notarized disk image"]
    fn replaces_the_app_by_a_notarized_one_only() {
        let image = PathBuf::from(std::env::var("EDI_DMG").unwrap());
        let version = std::env::var("EDI_DMG_VERSION").unwrap().parse().unwrap();
        let folder = tempfile::tempdir().unwrap();
        let app = app(folder.path(), "old");

        let error = replace(&app, &image, &Version::new(1, 2, 3)).unwrap_err();
        assert!(error.to_string().contains("another version"), "{error:#}");
        assert_eq!(content(&app), "old");

        let source = folder.path().join("source");
        fs::create_dir(&source).unwrap();
        let unsigned = super::tests::app(&source, "unsigned");
        let fake = folder.path().join("fake.dmg");
        run(Command::new("/usr/bin/hdiutil")
            .args(["create", "-quiet", "-srcfolder"])
            .arg(unsigned.parent().unwrap())
            .arg(&fake))
        .unwrap();
        let error = replace(&app, &fake, &version).unwrap_err();
        assert!(error.to_string().contains("not signed"), "{error:#}");
        assert_eq!(content(&app), "old");

        replace(&app, &image, &version).unwrap();
        assert!(app.join("Contents/MacOS/edinburgh-app").exists());
    }
}
