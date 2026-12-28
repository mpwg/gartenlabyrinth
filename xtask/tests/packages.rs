// SPDX-License-Identifier: AGPL-3.0-or-later

use std::{fs, path::PathBuf, process::Command};

// Build a small, isolated game through the real CLI and system packaging tools.
fn game(platform: &str) -> PathBuf {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../target")
        .join(format!("Test game {platform} {}", std::process::id()));
    fs::create_dir_all(root.join("src")).unwrap();
    fs::create_dir_all(root.join("assets/maps")).unwrap();
    fs::write(root.join("assets/maps/test.txt"), "Buchsbaum").unwrap();
    fs::write(root.join("LICENSE"), "AGPL-3.0-or-later").unwrap();
    fs::write(
        root.join("Cargo.toml"),
        format!(
            r#"
        [workspace]
        [package]
        name = "gartenlabyrinth"
        version = "{}"
        edition = "2024"
        [lib]
        crate-type = ["cdylib"]
    "#,
            env!("CARGO_PKG_VERSION")
        ),
    )
    .unwrap();
    fs::write(
        root.join("src/main.rs"),
        r#"
        // SPDX-License-Identifier: AGPL-3.0-or-later
        fn main() {
            let exe = std::env::current_exe().unwrap();
            let map = exe.parent().unwrap().join("../Resources/assets/maps/test.txt");
            print!("{} {}", env!("CARGO_PKG_VERSION"), std::fs::read_to_string(map).unwrap());
        }
    "#,
    )
    .unwrap();
    fs::write(
        root.join("src/lib.rs"),
        r#"
        // SPDX-License-Identifier: AGPL-3.0-or-later
        #[unsafe(no_mangle)]
        pub extern "C" fn ANativeActivity_onCreate() {}
    "#,
    )
    .unwrap();
    assert!(
        Command::new(env!("CARGO"))
            .current_dir(&root)
            .args(["generate-lockfile", "--offline"])
            .status()
            .unwrap()
            .success()
    );
    assert!(
        Command::new(env!("CARGO_BIN_EXE_xtask"))
            .current_dir(&root)
            .arg(platform)
            .status()
            .unwrap()
            .success()
    );
    root
}

#[cfg(target_os = "macos")]
#[test]
fn mac_app_launches_with_the_bundled_assets_and_version() {
    let root = game("macos");
    let app = root.join("target/dist/Gartenlabyrinth.app");
    assert!(app.is_dir(), "macOS-Bundle fehlt");
    let entry = |key| {
        Command::new("plutil")
            .args(["-extract", key, "raw", "-o", "-", "--"])
            .arg(app.join("Contents/Info.plist"))
            .output()
            .unwrap()
            .stdout
    };
    let exe = String::from_utf8(entry("CFBundleExecutable")).unwrap();
    let run = Command::new(app.join("Contents/MacOS").join(exe.trim()))
        .current_dir(&app)
        .output()
        .unwrap();
    assert!(run.status.success(), "{:?}", run.stderr);
    let version = String::from_utf8(entry("CFBundleShortVersionString")).unwrap();
    assert_eq!(
        String::from_utf8(run.stdout).unwrap(),
        format!("{} Buchsbaum", version.trim())
    );
    let icon = String::from_utf8(entry("CFBundleIconFile")).unwrap();
    let icon_file = app.join("Contents/Resources").join(icon.trim());
    assert!(icon_file.is_file(), "App-Symbol fehlt");
    let image = Command::new("sips")
        .args(["-g", "pixelWidth"])
        .arg(icon_file)
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&image.stdout).contains("pixelWidth: 1024"));
    assert!(
        Command::new("codesign")
            .args(["--verify", "--strict"])
            .arg(app)
            .status()
            .unwrap()
            .success()
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
#[ignore = "benötigt ANDROID_HOME, Android-NDK und JDK"]
fn apk_contains_launchable_native_activity_arm64_library_and_asset_root() {
    let root = game("android");
    let apk = root.join("target/dist/Gartenlabyrinth.apk");
    let read = |name| {
        Command::new("unzip")
            .arg("-p")
            .arg(&apk)
            .arg(name)
            .output()
            .unwrap()
            .stdout
    };
    assert_eq!(read("assets/maps/test.txt"), b"Buchsbaum");
    let lib = read("lib/arm64-v8a/libgartenlabyrinth.so");
    assert_eq!(lib.get(..5), Some(b"\x7fELF\x02".as_slice()));
    assert_eq!(lib[18], 183, "AArch64");
    let sdk = PathBuf::from(std::env::var_os("ANDROID_HOME").unwrap());
    let aapt = fs::read_dir(sdk.join("build-tools"))
        .unwrap()
        .map(|entry| entry.unwrap().path().join("aapt2"))
        .find(|path| path.is_file())
        .unwrap();
    let info = Command::new(aapt)
        .args(["dump", "badging"])
        .arg(&apk)
        .output()
        .unwrap();
    let badge = String::from_utf8(info.stdout).unwrap();
    assert!(
        badge.contains("launchable-activity: name='android.app.NativeActivity'"),
        "{badge}"
    );
    assert!(
        badge.contains("minSdkVersion:'28'") || badge.contains("sdkVersion:'28'"),
        "{badge}"
    );
    assert!(badge.contains(concat!("versionName='", env!("CARGO_PKG_VERSION"), "'")));
    assert!(badge.contains("application-icon-"), "{badge}");
    fs::remove_dir_all(root).unwrap();
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "benötigt ANDROID_HOME, Android-NDK und JDK"]
fn all_produces_both_platforms_in_the_same_directory() {
    let root = game("all");
    let dist = root.join("target/dist");
    assert!(dist.join("Gartenlabyrinth.app").is_dir());
    assert!(dist.join("Gartenlabyrinth.apk").is_file());
    fs::remove_dir_all(root).unwrap();
}
