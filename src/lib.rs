// SPDX-License-Identifier: AGPL-3.0-or-later
mod audio;
mod controls;
mod gpu;
mod metrics;
mod platform;
mod scene;
mod session;
mod ui;
#[cfg(not(target_os = "android"))]
pub use platform::run;
