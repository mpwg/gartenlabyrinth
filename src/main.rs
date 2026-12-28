// SPDX-License-Identifier: AGPL-3.0-or-later
#[cfg(not(target_os = "android"))]
fn main() -> Result<(), String> {
    gartenlabyrinth::run()
}

// NativeActivity enters the library through android_main.
#[cfg(target_os = "android")]
fn main() {}
