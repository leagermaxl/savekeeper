//! Numbered copies of `tree` entries: `repeat` and `repeat_dirs` (SPEC-12 §4.3).

/// `f_000001` with `repeat: 3` → `f_000001`, `f_000002`, `f_000003`: the last
/// run of digits in the file name counts up from its value, keeping its width.
pub(crate) fn expand_repeat(path: &str, count: u32) -> Result<Vec<String>, String> {
    count_up(path, name_start(path), path.len(), count)
        .ok_or_else(|| format!("`repeat` needs a number in the file name: {path:?}"))?
}

/// `App 01/data/x.bin` with `repeat_dirs: 2` → `App 01/data/x.bin`,
/// `App 02/data/x.bin`: the same for the last run of digits in the folder part.
pub(crate) fn expand_dirs(path: &str, count: u32) -> Result<Vec<String>, String> {
    count_up(path, 0, name_start(path), count)
        .ok_or_else(|| format!("`repeat_dirs` needs a number in a folder name: {path:?}"))?
}

/// Start of the last path component.
fn name_start(path: &str) -> usize {
    path.rfind(['/', '\\']).map_or(0, |i| i + 1)
}

/// Copies of `path` with the last run of digits in `path[from..to]` counting
/// up; `None` if there are no digits.
fn count_up(path: &str, from: usize, to: usize, count: u32) -> Option<Result<Vec<String>, String>> {
    let part = &path[from..to];
    let end = part.rfind(|c: char| c.is_ascii_digit())? + 1;
    let start = part[..end]
        .char_indices()
        .rev()
        .take_while(|(_, c)| c.is_ascii_digit())
        .last()
        .map_or(end, |(i, _)| i);
    let digits = &part[start..end];
    let Ok(first) = digits.parse::<u64>() else {
        return Some(Err(format!("number in {path:?} is too large")));
    };
    let width = digits.len();
    let (head, tail) = (&path[..from + start], &path[from + end..]);
    Some(Ok((0..u64::from(count))
        .map(|k| format!("{head}{:0width$}{tail}", first + k))
        .collect()))
}
