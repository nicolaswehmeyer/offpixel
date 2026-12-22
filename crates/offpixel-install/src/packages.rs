//! Software by others that the installation needs and that is not part of this repository. Each package is
//! fetched from its author's own release, only after the user agreed, and must match a fixed checksum.

use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Copy, Debug)]
pub struct Package {
    pub name: &'static str,
    pub version: &'static str,
    pub author: &'static str,
    pub licence: &'static str,
    pub purpose: &'static str,
    pub home: &'static str,
    url: &'static str,
    /// `None` for what the TV fetches itself.
    sha256: Option<&'static str>,
}

pub const SLOPBRO: Package = Package {
    name: "SlopBro",
    version: "0.1.0",
    author: "throwaway96",
    licence: "AGPL-3.0",
    purpose: "Opens the TV for software of your choice (root)",
    home: "https://github.com/throwaway96/slopbro",
    url: "https://github.com/throwaway96/slopbro/releases/download/v0.1.0/slopbro_packed.py",
    sha256: Some("b0a7cb1294daf37d0f6eac404604dab468af700462de7a7ed41a0ed8df7f1ad8"),
};

/// SlopBro makes the TV download this one; it is listed so that the user knows.
pub const HOMEBREW_CHANNEL: Package = Package {
    name: "Homebrew Channel",
    version: "0.7.3",
    author: "webosbrew",
    licence: "MIT",
    purpose: "Keeps the TV open after a restart",
    home: "https://github.com/webosbrew/webos-homebrew-channel",
    url: "",
    sha256: None,
};

/// Our own, but too large for the app.
pub const WALLPAPERS: Package = Package {
    name: "Earth, Moon and Sun",
    version: "1",
    author: "NASA",
    licence: "public domain",
    purpose: "Six video wallpapers in 4K",
    home: "https://github.com/nicolaswehmeyer/offpixel/blob/main/docs/personal.md",
    url: "https://github.com/nicolaswehmeyer/offpixel/releases/download/wallpapers-1/earth-moon-sun.tar",
    sha256: Some("4f17873c3e75570539054c5fc2b2023da756f616a6cd8a5f19f36cd00525ea31"),
};

#[cfg(target_arch = "aarch64")]
const PYTHON_BUILD: (&str, &str) = (
    "https://github.com/astral-sh/python-build-standalone/releases/download/20261215/cpython-3.13.18%2B20261215-aarch64-apple-darwin-install_only_stripped.tar.gz",
    "d48c41b0e03bb060c3a87e18b00e4b1947671fb0286fa6c9066e1637f40c82c8",
);
#[cfg(not(target_arch = "aarch64"))]
const PYTHON_BUILD: (&str, &str) = (
    "https://github.com/astral-sh/python-build-standalone/releases/download/20261215/cpython-3.13.18%2B20261215-x86_64-apple-darwin-install_only_stripped.tar.gz",
    "f42a1c210e73a27dcbecb5bafc0ef6733b5d9f2606c73fc714ecef3e3428cfc0",
);

pub const PYTHON: Package = Package {
    name: "Python",
    version: "3.13.18",
    author: "Python Software Foundation, built by Astral",
    licence: "PSF-2.0",
    purpose: "Runs SlopBro on this Mac, in a folder of its own",
    home: "https://github.com/astral-sh/python-build-standalone",
    url: PYTHON_BUILD.0,
    sha256: Some(PYTHON_BUILD.1),
};

/// Apple's Python, if this Mac has it. `/usr/bin/python3` alone proves nothing: without the developer tools it
/// is a stand-in that opens a dialog.
fn system_python() -> Option<PathBuf> {
    let tools = Command::new("/usr/bin/xcode-select")
        .arg("-p")
        .output()
        .ok()?;
    if !tools.status.success() {
        return None;
    }
    let python = Path::new("/usr/bin/python3");
    let check = "import sys, ssl; sys.exit(sys.version_info < (3, 8))";
    let ok = Command::new(python)
        .args(["-c", check])
        .status()
        .is_ok_and(|s| s.success());
    ok.then(|| python.to_owned())
}

/// What rooting will download, on this Mac.
pub fn needed() -> Vec<Package> {
    let mut all = vec![SLOPBRO, HOMEBREW_CHANNEL];
    if system_python().is_none() {
        all.push(PYTHON);
    }
    all
}

/// Fetch a package into `dir`, or reuse an earlier download that still matches.
pub(crate) fn fetch(package: &Package, dir: &Path) -> Result<PathBuf, String> {
    let sha256 = package.sha256.ok_or("nothing to fetch")?;
    let file = dir.join(sha256);
    if checksum(&file).as_deref() == Some(sha256) {
        return Ok(file);
    }
    let part = dir.join(format!("{sha256}.part"));
    let ok = Command::new("/usr/bin/curl")
        .args(["-fsSL", "--proto", "=https", "--retry", "2", "-o"])
        .arg(&part)
        .arg(package.url)
        .status()
        .map_err(|e| e.to_string())?
        .success();
    if !ok {
        return Err(format!(
            "{} could not be downloaded. Is this Mac online?",
            package.name
        ));
    }
    if checksum(&part).as_deref() != Some(sha256) {
        let _ = std::fs::remove_file(&part);
        return Err(format!(
            "The download of {} does not match its checksum and was thrown away.",
            package.name
        ));
    }
    std::fs::rename(&part, &file).map_err(|e| e.to_string())?;
    Ok(file)
}

fn checksum(file: &Path) -> Option<String> {
    let out = Command::new("/usr/bin/shasum")
        .args(["-a", "256"])
        .arg(file)
        .output()
        .ok()?;
    let text = String::from_utf8(out.stdout).ok()?;
    Some(text.split(' ').next()?.to_owned()).filter(|s| s.len() == 64)
}

/// SlopBro and an interpreter for it, ready to run.
pub fn rooting_tool(dir: &Path) -> Result<(PathBuf, PathBuf), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let script = fetch(&SLOPBRO, dir)?;
    if let Some(python) = system_python() {
        return Ok((python, script));
    }
    let archive = fetch(&PYTHON, dir)?;
    let python = dir.join("python/bin/python3");
    if !python.exists() {
        let ok = Command::new("/usr/bin/tar")
            .arg("-xzf")
            .arg(&archive)
            .arg("-C")
            .arg(dir)
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            return Err("Python could not be unpacked.".into());
        }
    }
    Ok((python, script))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downloads_are_pinned_and_encrypted() {
        for p in [SLOPBRO, PYTHON, WALLPAPERS] {
            assert!(p.url.starts_with("https://github.com/"));
            assert_eq!(p.sha256.unwrap().len(), 64);
        }
    }

    /// `cargo test -p offpixel-install -- --ignored` after changing a version above.
    #[test]
    #[ignore = "downloads 23 MB"]
    fn the_real_packages_can_be_fetched_and_run() {
        let dir = std::env::temp_dir().join(format!("offpixel-packages-{}", std::process::id()));
        let (_, script) = rooting_tool(&dir).unwrap();
        let archive = fetch(&PYTHON, &dir).unwrap();
        let unpacked = Command::new("/usr/bin/tar")
            .args(["-xzf", archive.to_str().unwrap(), "-C"])
            .arg(&dir)
            .status();
        assert!(unpacked.unwrap().success());
        let help = Command::new(dir.join("python/bin/python3"))
            .arg(script)
            .arg("--help")
            .output()
            .unwrap();
        assert!(String::from_utf8_lossy(&help.stdout).contains("--webos-version"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn checksum_of_a_file() {
        let file = std::env::temp_dir().join(format!("offpixel-sum-{}", std::process::id()));
        std::fs::write(&file, "abc").unwrap();
        let sum = checksum(&file).unwrap();
        assert!(sum.starts_with("ba7816bf8f01cfea414140de5dae2223b00361a3"));
        std::fs::remove_file(&file).unwrap();
        assert_eq!(checksum(&file), None);
    }
}
