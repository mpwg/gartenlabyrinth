// SPDX-License-Identifier: AGPL-3.0-or-later

use super::{Result, VERSION, build, icon, run};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

const API: &str = "28";

fn version_code(major: u32, minor: u32, patch: u32) -> Result<u32> {
    if major > 2099 || minor > 999 || patch > 999 {
        return Err("Android versionCode erfordert MAJOR ≤ 2099 und MINOR/PATCH ≤ 999".into());
    }
    Ok(1 + major * 1_000_000 + minor * 1000 + patch)
}

fn latest(dir: &Path) -> Result<PathBuf> {
    let entries = fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    entries
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            let name = path.file_name()?.to_str()?.trim_start_matches("android-");
            let version = name
                .split('.')
                .map(str::parse::<u32>)
                .collect::<std::result::Result<Vec<_>, _>>()
                .ok()?;
            Some((version, path))
        })
        .max()
        .map(|(_, path)| path)
        .ok_or_else(|| format!("Keine stabile Version in {}", dir.display()).into())
}

fn android_icon(tools: &Path, work: &Path) -> Result<PathBuf> {
    let resources = work.join("res");
    let compiled = work.join("icons.zip");
    for (density, pixels) in [
        ("mdpi", 48),
        ("hdpi", 72),
        ("xhdpi", 96),
        ("xxhdpi", 144),
        ("xxxhdpi", 192),
    ] {
        let mipmap = resources.join(format!("mipmap-{density}"));
        fs::create_dir_all(&mipmap)?;
        icon(pixels, &mipmap.join("icon.png"))?;
    }
    run(Command::new(tools.join("aapt2"))
        .args(["compile", "--dir"])
        .arg(resources)
        .arg("-o")
        .arg(&compiled))?;
    Ok(compiled)
}

pub fn package() -> Result {
    let sdk = PathBuf::from(
        env::var_os("ANDROID_HOME").ok_or("Bitte ANDROID_HOME auf das Android-SDK setzen")?,
    );
    let tools = latest(&sdk.join("build-tools"))?;
    let platform = latest(&sdk.join("platforms"))?;
    let ndk = latest(&sdk.join("ndk"))?;
    let bin = ndk.join("toolchains/llvm/prebuilt/darwin-x86_64/bin");
    let clang = bin.join(format!("aarch64-linux-android{API}-clang"));
    run(build("aarch64-linux-android")
        .arg("--lib")
        .env("CC_aarch64_linux_android", &clang)
        .env(
            "CXX_aarch64_linux_android",
            bin.join(format!("aarch64-linux-android{API}-clang++")),
        )
        .env("AR_aarch64_linux_android", bin.join("llvm-ar"))
        .env("CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER", clang))?;

    fs::create_dir_all("target/dist")?;
    let work = env::current_dir()?.join("target/apk");
    let abi = work.join("lib/arm64-v8a");
    fs::create_dir_all(&abi)?;
    fs::copy(
        "target/aarch64-linux-android/release/libgartenlabyrinth.so",
        abi.join("libgartenlabyrinth.so"),
    )?;
    let manifest = work.join("AndroidManifest.xml");
    fs::write(
        &manifest,
        include_str!("../../packaging/AndroidManifest.xml"),
    )?;
    let unsigned = work.join("unsigned.apk");
    let aligned = work.join("aligned.apk");
    let apk = Path::new("target/dist/Gartenlabyrinth.apk");
    let sdk_level = platform.file_name().unwrap().to_string_lossy();
    let target_api = sdk_level
        .trim_start_matches("android-")
        .split('.')
        .next()
        .unwrap();
    let code = version_code(
        env!("CARGO_PKG_VERSION_MAJOR").parse()?,
        env!("CARGO_PKG_VERSION_MINOR").parse()?,
        env!("CARGO_PKG_VERSION_PATCH").parse()?,
    )?
    .to_string();
    run(Command::new(tools.join("aapt2"))
        .arg("link")
        .arg(android_icon(&tools, &work)?)
        .arg("--manifest")
        .arg(manifest)
        .arg("-I")
        .arg(platform.join("android.jar"))
        .args([
            "--min-sdk-version",
            API,
            "--target-sdk-version",
            target_api,
            "--version-name",
            VERSION,
            "--version-code",
            &code,
        ])
        .arg("-o")
        .arg(&unsigned))?;
    run(Command::new("zip")
        .arg("-q0rX")
        .arg(&unsigned)
        .args(["assets", "LICENSE"]))?;
    run(Command::new("zip")
        .current_dir(&work)
        .arg("-q0X")
        .arg(&unsigned)
        .arg("lib/arm64-v8a/libgartenlabyrinth.so"))?;
    run(Command::new(tools.join("zipalign"))
        .args(["-f", "-P", "16", "4"])
        .arg(&unsigned)
        .arg(&aligned))?;
    sign(&tools, &aligned, apk)?;
    run(Command::new(tools.join("zipalign"))
        .args(["-c", "-P", "16", "4"])
        .arg(apk))?;
    println!("Gartenlabyrinth {VERSION} · {}", apk.display());
    Ok(())
}

fn sign(tools: &Path, aligned: &Path, apk: &Path) -> Result {
    let java = env::var_os("JAVA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/opt/homebrew/opt/openjdk"))
        .join("bin");
    let key = Path::new("target/gartenlabyrinth-debug.p12");
    if !key.exists() {
        run(Command::new(java.join("keytool"))
            .args([
                "-genkeypair",
                "-alias",
                "debug",
                "-storetype",
                "PKCS12",
                "-keyalg",
                "RSA",
                "-keysize",
                "2048",
                "-validity",
                "10000",
                "-dname",
                "CN=Gartenlabyrinth Debug",
                "-storepass",
                "android",
                "-keystore",
            ])
            .arg(key))?;
    }
    let signer = || {
        let mut cmd = Command::new(java.join("java"));
        cmd.args(["--enable-native-access=ALL-UNNAMED", "-jar"])
            .arg(tools.join("lib/apksigner.jar"));
        cmd
    };
    run(signer()
        .args(["sign", "--ks"])
        .arg(key)
        .args([
            "--ks-key-alias",
            "debug",
            "--ks-pass",
            "pass:android",
            "--v4-signing-enabled",
            "false",
            "--out",
        ])
        .arg(apk)
        .arg(aligned))?;
    run(signer().arg("verify").arg(apk))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_codes_increase_across_minor_and_major_releases() {
        assert_eq!(version_code(0, 0, 0).unwrap(), 1);
        assert_eq!(version_code(0, 1, 999).unwrap(), 2000);
        assert_eq!(version_code(0, 2, 0).unwrap(), 2001);
        assert_eq!(version_code(0, 999, 999).unwrap(), 1_000_000);
        assert_eq!(version_code(1, 0, 0).unwrap(), 1_000_001);
        assert_eq!(version_code(2099, 999, 999).unwrap(), 2_100_000_000);
    }

    #[test]
    fn version_codes_reject_collisions_and_overflow() {
        assert!(version_code(0, 0, 1000).is_err());
        assert!(version_code(0, 1000, 0).is_err());
        assert!(version_code(2100, 0, 0).is_err());
        assert!(version_code(u32::MAX, 0, 0).is_err());
    }
}
