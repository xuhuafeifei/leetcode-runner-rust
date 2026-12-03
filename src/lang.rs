//! LeetCode language slugs, file extensions, display names and comment prefixes.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lang {
    /// The `lang`/`langSlug` LeetCode uses.
    pub slug: &'static str,
    pub ext: &'static str,
    pub name: &'static str,
    /// The line-comment prefix for the metadata header.
    pub comment: &'static str,
}

const fn l(slug: &'static str, ext: &'static str, name: &'static str, comment: &'static str) -> Lang {
    Lang { slug, ext, name, comment }
}

/// The languages worth offering first, in picker order.
pub const ALL: &[Lang] = &[
    l("cpp", "cpp", "C++", "//"),
    l("java", "java", "Java", "//"),
    l("python3", "py", "Python 3", "#"),
    l("python", "py", "Python", "#"),
    l("golang", "go", "Go", "//"),
    l("rust", "rs", "Rust", "//"),
    l("javascript", "js", "JavaScript", "//"),
    l("typescript", "ts", "TypeScript", "//"),
    l("c", "c", "C", "//"),
    l("csharp", "cs", "C#", "//"),
    l("kotlin", "kt", "Kotlin", "//"),
    l("swift", "swift", "Swift", "//"),
    l("ruby", "rb", "Ruby", "#"),
    l("scala", "scala", "Scala", "//"),
    l("php", "php", "PHP", "//"),
    l("dart", "dart", "Dart", "//"),
    l("elixir", "ex", "Elixir", "#"),
    l("erlang", "erl", "Erlang", "%"),
    l("racket", "rkt", "Racket", ";"),
    l("mysql", "sql", "MySQL", "--"),
    l("mssql", "sql", "MS SQL Server", "--"),
    l("oraclesql", "sql", "Oracle", "--"),
    l("pythondata", "py", "Pandas", "#"),
];

pub fn by_slug(slug: &str) -> Option<&'static Lang> {
    ALL.iter().find(|lang| lang.slug == slug)
}

/// The language for a file extension. `py` means Python 3 here: that is what
/// LeetCode judges by default.
pub fn by_ext(ext: &str) -> Option<&'static Lang> {
    let ext = ext.trim_start_matches('.').to_ascii_lowercase();
    if ext == "py" {
        return by_slug("python3");
    }
    ALL.iter().find(|lang| lang.ext == ext)
}

pub fn by_name(name: &str) -> Option<&'static Lang> {
    let name = name.to_ascii_lowercase();
    ALL.iter().find(|lang| lang.name.to_ascii_lowercase() == name || lang.slug == name)
}

/// The extension to use for a LeetCode slug; unknown slugs fall back to the
/// slug itself so a file still gets a stable name.
pub fn ext_for(slug: &str) -> &str {
    by_slug(slug).map_or("txt", |lang| lang.ext)
}

pub fn header_comment(slug: &str) -> &'static str {
    by_slug(slug).map_or("//", |lang| lang.comment)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensions_round_trip() {
        assert_eq!(by_ext("rs").map(|l| l.slug), Some("rust"));
        assert_eq!(by_ext(".CPP").map(|l| l.slug), Some("cpp"));
        assert_eq!(by_ext("py").map(|l| l.slug), Some("python3"));
        assert_eq!(by_ext("sql").map(|l| l.slug), Some("mysql"));
        assert_eq!(by_ext("nope"), None);
    }

    #[test]
    fn slugs_have_extensions_and_comment_prefixes() {
        for slug in ["cpp", "python3", "rust", "mysql", "erlang"] {
            let lang = by_slug(slug).expect(slug);
            assert!(!lang.ext.is_empty());
            assert!(!lang.comment.is_empty());
        }
        assert_eq!(header_comment("python3"), "#");
        assert_eq!(header_comment("mysql"), "--");
        assert_eq!(header_comment("unknown"), "//");
    }
}
