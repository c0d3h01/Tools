//! Turning archive names into safe relative paths.

/// Normalizes an entry name into a relative path that cannot escape the
/// folder it is extracted into, or returns `None` if that is impossible.
///
/// - `\` is treated as a separator and output uses `/`;
/// - leading `/`, a drive letter (`C:`) and empty or `.` components are
///   dropped;
/// - any `..` component, a NUL character, or a name that is empty after
///   cleaning gives `None`;
/// - a trailing `/` (a directory) is kept.
///
/// ```
/// use tools_zip::safe_path;
/// assert_eq!(safe_path("a/./b//c.txt").as_deref(), Some("a/b/c.txt"));
/// assert_eq!(safe_path("/etc/passwd").as_deref(), Some("etc/passwd"));
/// assert_eq!(safe_path("C:\\x\\y").as_deref(), Some("x/y"));
/// assert_eq!(safe_path("a/../../b"), None);
/// ```
pub fn safe_path(name: &str) -> Option<String> {
    if name.contains('\0') {
        return None;
    }
    let unified = name.replace('\\', "/");
    let mut rest = unified.as_str();
    let b = rest.as_bytes();
    if b.len() >= 2 && b[1] == b':' && b[0].is_ascii_alphabetic() {
        rest = &rest[2..];
    }
    let is_dir = rest.ends_with('/');
    let mut parts = Vec::new();
    for c in rest.split('/') {
        match c {
            "" | "." => {}
            ".." => return None,
            _ => parts.push(c),
        }
    }
    if parts.is_empty() {
        return None;
    }
    let mut out = parts.join("/");
    if is_dir {
        out.push('/');
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cases() {
        let ok = |a: &str, b: &str| assert_eq!(safe_path(a).as_deref(), Some(b), "{a}");
        ok("file.txt", "file.txt");
        ok("dir/", "dir/");
        ok("./dir/./f", "dir/f");
        ok("//server/share/f", "server/share/f");
        ok("a\\b\\c", "a/b/c");
        ok("C:/Windows/x", "Windows/x");
        ok("..foo/bar..", "..foo/bar..");
        ok("über/naïve.txt", "über/naïve.txt");
        for bad in ["", "/", ".", "./", "..", "../x", "a/..", "a/../b", "a\\..\\b", "x\0y", "C:"] {
            assert_eq!(safe_path(bad), None, "{bad:?}");
        }
    }
}
