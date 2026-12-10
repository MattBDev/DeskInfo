//! # Pictures and where their files live
//!
//! A profile refers to its pictures with `{picture:path}` tokens. The aim is that a profile and
//! its pictures can be copied to another PC together, so:
//!
//! - A picture chosen from the profile's own folder is stored as a **relative** path
//!   (`{picture:logo.png}`), which DeskInfo looks up next to the profile.
//! - Pictures imported from a BgInfo file are first written to DeskInfo's own pictures folder
//!   (the profile isn't saved yet, so it has no folder). When the profile is saved, they're
//!   copied next to it and their paths become relative.
//! - The preview runs on a copy of the profile in a temporary folder, so it gets full paths.
//!
//! Chapter 6 of the guide follows one "Insert picture…" click through these functions.

use crate::config::Config;
use crate::template::map_pictures;
use std::path::{Path, PathBuf};

/// Where pictures imported from BgInfo files wait until their profile is saved. The engine uses
/// the same folder for `--config file.bgi`.
pub(super) fn import_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("DeskInfo")
        .join("pictures")
}

/// Calls `change` on every picture token in the profile: the title, labels and values.
fn for_each_picture(cfg: &mut Config, mut change: impl FnMut(&mut String)) {
    let mut edit = |text: &mut String| {
        if text.contains("{picture:") {
            *text = map_pictures(text, |_, picture| change(&mut picture.path));
        }
    };
    edit(&mut cfg.title);
    for line in &mut cfg.lines {
        edit(&mut line.label);
        edit(&mut line.value);
    }
}

/// `path` as it should be stored: relative if it's inside `profile_dir`, else unchanged.
pub(super) fn stored_path(path: &Path, profile_dir: Option<&Path>) -> String {
    profile_dir
        .and_then(|dir| path.strip_prefix(dir).ok())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| path.to_path_buf())
        .to_string_lossy()
        .to_string()
}

/// A copy of the profile with every relative picture path made full, for the preview (which
/// runs on a copy of the profile in a temporary folder).
pub(super) fn for_preview(cfg: &Config, profile_dir: Option<&Path>) -> Config {
    let mut copy = cfg.clone();
    if let Some(dir) = profile_dir {
        for_each_picture(&mut copy, |path| {
            if !path.contains('%') && Path::new(path.as_str()).is_relative() {
                *path = dir.join(path.as_str()).to_string_lossy().to_string();
            }
        });
    }
    copy
}

/// Before saving the profile in `profile_dir`: copies pictures waiting in [`import_dir`] next
/// to it, and makes picture paths inside `profile_dir` relative. Returns a message for each
/// picture that couldn't be copied (its full path is kept, so it still shows).
pub(super) fn keep_with_profile(cfg: &mut Config, profile_dir: &Path) -> Vec<String> {
    let waiting = import_dir();
    let mut problems = Vec::new();
    for_each_picture(cfg, |path| {
        let file = PathBuf::from(path.as_str());
        if file.parent() == Some(waiting.as_path())
            && let Some(name) = file.file_name()
        {
            let target = profile_dir.join(name);
            // Same name means same picture (the name is a fingerprint of the contents).
            if target.exists() || std::fs::copy(&file, &target).is_ok() {
                *path = name.to_string_lossy().to_string();
            } else {
                problems.push(format!(
                    "{} couldn't be copied next to the profile.",
                    file.display()
                ));
            }
            return;
        }
        *path = stored_path(&file, Some(profile_dir));
    });
    problems
}
