//! `ManifestEntry.link_target`: where a link points, without the user name
//! (SPEC-10 §4.3, «Ссылки»).

use std::path::{Component, Path, PathBuf};

use sk_core::env::Environment;
use sk_core::path::to_extended;
use sk_core::privacy::redact;

use super::path_template;

/// Target of the link at `link`, a part of the finding with the root `root`;
/// `None` if it cannot be read. The link itself is read, not followed.
pub(crate) fn read(link: &Path, root: &Path, env: &Environment) -> Option<String> {
    let target = std::fs::read_link(to_extended(link)).ok()?;
    Some(convert(&target, link, root, env))
}

/// Manifest form of `target`: a relative path that never leaves the root of
/// the finding is kept, anything else (absolute, from the root of the drive,
/// climbing out with `..`) becomes a template.
pub(crate) fn convert(target: &Path, link: &Path, root: &Path, env: &Environment) -> String {
    let text = if stays_inside(target, link, root) {
        target.to_string_lossy().into_owned()
    } else {
        // `join` keeps the drive of the link for `\Users\...`.
        let full = link.parent().unwrap_or(root).join(target);
        path_template(&normalize(&full), env).as_str().to_owned()
    };
    without_user_name(&text, env)
}

/// `text`, redacted if the user name is still in it: no token covers the profile
/// of the user on another drive, for example.
pub(crate) fn without_user_name(text: &str, env: &Environment) -> String {
    let user = env.user_name.to_lowercase();
    if !user.is_empty() && text.to_lowercase().contains(&user) {
        redact(text, env)
    } else {
        text.to_owned()
    }
}

/// Whether `target`, read from the folder of `link`, is below `root` at every
/// step: `..\..\Max\Game` may end inside but names what is outside.
fn stays_inside(target: &Path, link: &Path, root: &Path) -> bool {
    let Some(Ok(folder)) = link.parent().map(|p| p.strip_prefix(root)) else {
        return false;
    };
    let mut depth = folder.components().count();
    for component in target.components() {
        match component {
            Component::Normal(_) => depth += 1,
            Component::CurDir => {}
            Component::ParentDir if depth > 0 => depth -= 1,
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return false,
        }
    }
    true
}

/// Resolves `.` and `..` lexically.
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}
