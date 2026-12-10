//! List filters mirrored from JetBrains QFilter chain:
//! category / difficulty / status (playlist lives in `playlists`).

use crate::model::Brief;

pub const ALL: &str = "";

pub const CATEGORY: &[(&str, &str)] = &[
    (ALL, "category.all"),
    ("algorithms", "category.algorithms"),
    ("database", "category.database"),
    ("shell", "category.shell"),
    ("concurrency", "category.concurrency"),
    ("javascript", "category.javascript"),
];

pub const DIFFICULTY: &[(&str, &str)] = &[
    (ALL, "difficulty.all"),
    ("EASY", "difficulty.easy"),
    ("MEDIUM", "difficulty.medium"),
    ("HARD", "difficulty.hard"),
];

pub const STATUS: &[(&str, &str)] = &[
    (ALL, "status.all"),
    ("ac", "status.ac"),
    ("tried", "status.tried"),
    ("todo", "status.todo"),
];

const JS_FIDS: &[&str] = &[
    "2618", "2619", "2620", "2621", "2622", "2623", "2624", "2625", "2626", "2627", "2628", "2629",
    "2630", "2631", "2632", "2633", "2634", "2635", "2636", "2637", "2648", "2649", "2650", "2665",
    "2666", "2667", "2675", "2676", "2677", "2690", "2691", "2692", "2693", "2694", "2695", "2700",
    "2703", "2704", "2705", "2715", "2721", "2722", "2723", "2724", "2725", "2726", "2727", "2754",
    "2755", "2756", "2757", "2758", "2759", "2774", "2775", "2776", "2777", "2794", "2795", "2796",
    "2797", "2803", "2804", "2805", "2821", "2822", "2823",
];

/// Categories that sit beside Algorithms in the site UI (not “all problems”).
const SPECIALIZED: &[&str] = &["database", "shell", "concurrency"];

pub fn category_matches(problem: &Brief, category: &str) -> bool {
    let slug = category.trim();
    if slug.is_empty() {
        return true;
    }
    if slug == "javascript" {
        return JS_FIDS.iter().any(|id| *id == problem.frontend_question_id.trim());
    }
    // Algorithms ≈ everything that is not a specialized category (distinct from All).
    if slug == "algorithms" {
        if JS_FIDS.iter().any(|id| *id == problem.frontend_question_id.trim()) {
            return false;
        }
        return !problem.topic_tags.iter().any(|tag| {
            let tag = tag.slug.as_str();
            SPECIALIZED.contains(&tag) || tag == "pandas"
        });
    }
    let want = if slug == "pandas" { "database" } else { slug };
    problem.topic_tags.iter().any(|tag| tag.slug == want)
}

pub fn difficulty_matches(problem: &Brief, difficulty: &str) -> bool {
    let want = difficulty.trim();
    if want.is_empty() {
        return true;
    }
    problem
        .difficulty
        .as_deref()
        .map(|value| value.eq_ignore_ascii_case(want))
        .unwrap_or(false)
}

/// Normalize GraphQL / remapped status into `ac` | `tried` | `todo`.
pub fn status_bucket(status: Option<&str>) -> &'static str {
    match status.map(|value| value.to_ascii_lowercase()).as_deref() {
        Some("ac") => "ac",
        Some("tried") | Some("notac") => "tried",
        Some("not_started") | None | Some("") => "todo",
        // GraphQL sometimes leaves null for untouched; anything else treat as tried.
        Some(_) => "tried",
    }
}

pub fn status_matches(problem: &Brief, status: &str) -> bool {
    let want = status.trim();
    if want.is_empty() {
        return true;
    }
    status_bucket(problem.status.as_deref()) == want
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::TagName;

    fn brief(fid: &str, difficulty: &str, status: Option<&str>, tags: &[&str]) -> Brief {
        Brief {
            frontend_question_id: fid.into(),
            difficulty: Some(difficulty.into()),
            status: status.map(str::to_owned),
            topic_tags: tags
                .iter()
                .map(|slug| TagName { slug: (*slug).into(), ..Default::default() })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn difficulty_filter() {
        let easy = brief("1", "EASY", None, &[]);
        assert!(difficulty_matches(&easy, "EASY"));
        assert!(difficulty_matches(&easy, "easy"));
        assert!(!difficulty_matches(&easy, "HARD"));
        assert!(difficulty_matches(&easy, ""));
    }

    #[test]
    fn status_filter() {
        let ac = brief("1", "EASY", Some("ac"), &[]);
        let todo = brief("2", "EASY", None, &[]);
        assert!(status_matches(&ac, "ac"));
        assert!(!status_matches(&ac, "todo"));
        assert!(status_matches(&todo, "todo"));
        assert!(status_matches(&todo, ""));
    }

    #[test]
    fn category_database() {
        let db = brief("175", "EASY", None, &["database"]);
        assert!(category_matches(&db, "database"));
        assert!(!category_matches(&brief("1", "EASY", None, &["array"]), "database"));
    }

    #[test]
    fn category_algorithms_excludes_specialized() {
        let algo = brief("1", "EASY", None, &["array"]);
        let db = brief("175", "EASY", None, &["database"]);
        assert!(category_matches(&algo, ""));
        assert!(category_matches(&db, ""));
        assert!(category_matches(&algo, "algorithms"));
        assert!(!category_matches(&db, "algorithms"));
        assert!(category_matches(&db, "database"));
        let js = brief("2618", "EASY", None, &["array"]);
        assert!(!category_matches(&js, "algorithms"));
        assert!(category_matches(&js, "javascript"));
    }
}
