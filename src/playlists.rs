//! Static curated lists from JetBrains leetcode-runner (Hot100 / Interview 150).
//!
//! Old Deep Coding stored 0-based indices into the full question array and matched
//! with `frontendQuestionId - 1`. We store frontend ids (`index + 1`) the same way.

use std::collections::HashSet;
use std::sync::OnceLock;

use crate::model::Brief;

pub const ALL: &str = "";
pub const HOT100: &str = "hot100";
pub const INTERVIEW150: &str = "interview150";

/// 题单下拉：(storage slug, i18n key).
pub const OPTIONS: &[(&str, &str)] = &[
    (ALL, "playlist.all"),
    (HOT100, "playlist.hot100"),
    (INTERVIEW150, "playlist.interview150"),
];

/// Indices from Hot100Panel.getHot100() — treat as frontend_id - 1.
const HOT100_INDEX: &[u16] = &[
    0, 48, 127, 282, 10, 14, 41, 2, 437, 559, 238, 75, 52, 55, 188, 237, 40, 72, 53, 47, 239, 159,
    205, 233, 140, 141, 20, 1, 18, 23, 24, 137, 147, 22, 145, 93, 103, 225, 100, 542, 101, 107, 97,
    229, 198, 113, 104, 436, 235, 123, 199, 993, 206, 207, 45, 77, 16, 38, 21, 78, 130, 50, 34, 73,
    33, 32, 152, 3, 19, 154, 393, 738, 83, 214, 346, 294, 120, 54, 44, 762, 69, 117, 197, 278, 321,
    138, 299, 151, 415, 31, 61, 63, 4, 1142, 71, 135, 168, 74, 30, 286,
];

/// Indices from Interview150Panel.getInter150().
const INTERVIEW150_INDEX: &[u16] = &[
    87, 26, 25, 79, 168, 188, 120, 121, 54, 44, 273, 379, 237, 133, 134, 41, 12, 11, 57, 13, 150, 5,
    27, 67, 124, 391, 166, 10, 14, 208, 2, 29, 75, 35, 53, 47, 72, 288, 382, 204, 289, 241, 48, 0,
    201, 218, 127, 227, 55, 56, 451, 19, 70, 154, 149, 223, 140, 1, 20, 137, 91, 24, 18, 81, 60, 85,
    145, 103, 99, 225, 100, 104, 105, 116, 113, 111, 128, 123, 172, 221, 235, 198, 636, 101, 102,
    529, 229, 97, 199, 129, 132, 398, 206, 209, 908, 432, 126, 207, 210, 211, 16, 76, 45, 38, 51, 21,
    78, 107, 147, 426, 22, 52, 917, 34, 73, 161, 32, 33, 152, 3, 214, 501, 372, 294, 66, 189, 190,
    135, 136, 200, 8, 65, 171, 68, 49, 148, 69, 197, 138, 321, 299, 119, 63, 62, 4, 96, 71, 122, 187,
    220,
];

fn set_from_index(indices: &[u16]) -> HashSet<u32> {
    indices.iter().map(|&i| u32::from(i) + 1).collect()
}

fn hot100_ids() -> &'static HashSet<u32> {
    static SET: OnceLock<HashSet<u32>> = OnceLock::new();
    SET.get_or_init(|| set_from_index(HOT100_INDEX))
}

fn interview150_ids() -> &'static HashSet<u32> {
    static SET: OnceLock<HashSet<u32>> = OnceLock::new();
    SET.get_or_init(|| set_from_index(INTERVIEW150_INDEX))
}

fn parse_fid(problem: &Brief) -> Option<u32> {
    problem.frontend_question_id.trim().parse().ok()
}

pub fn matches(problem: &Brief, playlist: &str) -> bool {
    match playlist.trim() {
        "" => true,
        HOT100 => parse_fid(problem).map(|id| hot100_ids().contains(&id)).unwrap_or(false),
        INTERVIEW150 => parse_fid(problem).map(|id| interview150_ids().contains(&id)).unwrap_or(false),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn brief(fid: &str) -> Brief {
        Brief { frontend_question_id: fid.into(), ..Default::default() }
    }

    #[test]
    fn hot100_includes_two_sum() {
        assert!(matches(&brief("1"), HOT100));
        assert!(matches(&brief("49"), HOT100));
        assert!(!matches(&brief("9999"), HOT100));
    }

    #[test]
    fn interview150_size() {
        assert_eq!(interview150_ids().len(), INTERVIEW150_INDEX.len());
        assert!(matches(&brief("1"), INTERVIEW150)); // index 0 → fid 1
    }
}
