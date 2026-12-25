//! Paths as text, with `/` between folders, also for files that do not exist.

/// The folder that a file is in.
pub fn folder_of(path: &str) -> &str {
    match path.rfind('/') {
        Some(0) => "/",
        Some(end) => &path[..end],
        None => ".",
    }
}

/// Follows `path` from a folder, and takes out `.` and `..`.
pub fn join(folder: &str, path: &str) -> String {
    let is_absolute = path.starts_with('/') || path.as_bytes().get(1) == Some(&b':');
    let whole = if is_absolute {
        path.to_owned()
    } else {
        format!("{folder}/{path}")
    };
    let mut parts = vec![];
    for part in whole.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    let start = if whole.starts_with('/') { "/" } else { "" };
    format!("{start}{}", parts.join("/"))
}

/// How to get from a folder to a file.
pub fn relative(folder: &str, path: &str) -> String {
    let split = |path: &str| -> Vec<String> {
        path.split('/')
            .filter(|part| !part.is_empty())
            .map(str::to_owned)
            .collect()
    };
    let (from, to) = (split(folder), split(path));
    let same = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let up = from[same..].iter().map(|_| "..".to_owned());
    up.chain(to[same..].iter().cloned())
        .collect::<Vec<_>>()
        .join("/")
}

/// The nearest `package.json` in a folder or around it.
pub fn find_package_file(folder: &str) -> Option<String> {
    let mut folder = folder;
    loop {
        let path = format!("{}/package.json", folder.trim_end_matches('/'));
        if pure_typescript::System::file_exists(&path) {
            return Some(path);
        }
        let outer = folder_of(folder);
        if outer == folder {
            return None;
        }
        folder = outer;
    }
}

/// Where a package is installed: the path up to and with the name after the last `node_modules`. `None` for code that is not from npm.
pub fn installed_at(path: &str) -> Option<&str> {
    let start = "/node_modules/";
    // A name that is empty does not count, so an earlier one could.
    let mut end = path.len();
    while let Some(index) = path[..end].rfind(start) {
        let from = index + start.len();
        if let Some(length) = package_name_length(&path[from..]) {
            return Some(&path[..from + length]);
        }
        end = index;
    }
    None
}

/// How much of a path is `name` or `@scope/name`.
fn package_name_length(path: &str) -> Option<usize> {
    let part = |from: usize| {
        path[from..]
            .find('/')
            .map_or(path.len(), |length| from + length)
    };
    let first = part(0);
    if path.starts_with('@') && first > 1 && first + 1 < path.len() {
        let second = part(first + 1);
        if second > first + 1 {
            return Some(second);
        }
    }
    (first > 0).then_some(first)
}

/// The name of the package in an import such as `@scope/name/part`, whatever it starts with.
pub fn package_part(specifier: &str) -> Option<&str> {
    package_name_length(specifier).map(|length| &specifier[..length])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_paths() {
        assert_eq!(join("/a/b", "../c/./d.ts"), "/a/c/d.ts");
        assert_eq!(join("/a", "/b//c"), "/b/c");
        assert_eq!(relative("/a/b", "/a/c/d.ts"), "../c/d.ts");
        assert_eq!(relative("/a", "/a/c.ts"), "c.ts");
        assert_eq!(folder_of("/a"), "/");
    }

    #[test]
    fn finds_installed_packages() {
        let nested = "/a/node_modules/x/node_modules/@s/y/index.js";
        assert_eq!(
            installed_at(nested),
            Some("/a/node_modules/x/node_modules/@s/y")
        );
        assert_eq!(installed_at("/a/node_modules/x"), Some("/a/node_modules/x"));
        assert_eq!(installed_at("/a/src/x.js"), None);
        assert_eq!(package_part("@s/y/part"), Some("@s/y"));
        assert_eq!(package_part("y/part"), Some("y"));
    }
}
