// SPDX-License-Identifier: AGPL-3.0-or-later

use std::{error::Error, fs, path::Path, process::Command};

mod android;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;
const VERSION: &str = env!("CARGO_PKG_VERSION");

fn main() -> Result {
    match std::env::args().nth(1).as_deref() {
        Some("macos") => macos(),
        Some("android") => android::package(),
        Some("all") => {
            macos()?;
            android::package()
        }
        _ => Err("Aufruf: cargo run -p xtask -- macos|android|all".into()),
    }
}

fn run(cmd: &mut Command) -> Result {
    let status = cmd.status().map_err(|e| format!("{cmd:?}: {e}"))?;
    if !status.success() {
        return Err(format!("{cmd:?}: {status}").into());
    }
    Ok(())
}

fn build(target: &str) -> Command {
    let mut cargo = Command::new(env!("CARGO"));
    cargo.args([
        "build",
        "--locked",
        "--release",
        "--target-dir",
        "target",
        "--target",
        target,
        "-p",
        "gartenlabyrinth",
    ]);
    cargo
}

fn icon(pixels: u32, output: &Path) -> Result {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../packaging/icon.png");
    run(Command::new("sips")
        .arg("-Z")
        .arg(pixels.to_string())
        .arg(source)
        .arg("--out")
        .arg(output)
        .stdout(std::process::Stdio::null()))
}

fn mac_icon(resources: &Path) -> Result {
    // Modern ICNS entries contain ordinary PNGs. Chunk lengths include the
    // four-byte type and four-byte big-endian size, including for the file.
    let mut icns = b"icns\0\0\0\0".to_vec();
    let tmp = Path::new("target/mac-icon.png");
    for (size, tag) in [
        (32, b"ic11"),
        (64, b"ic12"),
        (128, b"ic07"),
        (256, b"ic08"),
        (512, b"ic09"),
        (1024, b"ic10"),
    ] {
        icon(size, tmp)?;
        let png = fs::read(tmp)?;
        icns.extend_from_slice(tag);
        icns.extend_from_slice(&u32::try_from(png.len() + 8)?.to_be_bytes());
        icns.extend(png);
    }
    let len = u32::try_from(icns.len())?;
    icns[4..8].copy_from_slice(&len.to_be_bytes());
    fs::write(resources.join("Gartenlabyrinth.icns"), icns)?;
    Ok(())
}

fn macos() -> Result {
    run(build("aarch64-apple-darwin").args(["--bin", "gartenlabyrinth"]))?;
    let bundle = Path::new("target/dist/Gartenlabyrinth.app");
    let contents = bundle.join("Contents");
    let resources = contents.join("Resources");
    if bundle.exists() {
        fs::remove_dir_all(bundle)?;
    }
    fs::create_dir_all(contents.join("MacOS"))?;
    fs::create_dir_all(&resources)?;
    fs::copy(
        "target/aarch64-apple-darwin/release/gartenlabyrinth",
        contents.join("MacOS/gartenlabyrinth"),
    )?;
    fs::copy("LICENSE", resources.join("LICENSE"))?;
    run(Command::new("cp").args(["-R", "assets"]).arg(&resources))?;
    mac_icon(&resources)?;
    let plist = contents.join("Info.plist");
    fs::write(
        &plist,
        include_str!("../../packaging/Info.plist").replace("@VERSION@", VERSION),
    )?;
    run(Command::new("plutil").arg("-lint").arg(plist))?;
    run(Command::new("codesign")
        .args(["--force", "--sign", "-"])
        .arg(bundle))?;
    run(Command::new("codesign")
        .args(["--verify", "--strict"])
        .arg(bundle))?;
    println!("Gartenlabyrinth {VERSION} · {}", bundle.display());
    Ok(())
}
