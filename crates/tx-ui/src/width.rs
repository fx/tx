use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

pub fn clusters(line: &str) -> impl Iterator<Item = (&str, u32)> {
    line.graphemes(true)
        .map(|cluster| (cluster, cells(cluster)))
}

#[must_use]
pub fn width(line: &str) -> u32 {
    clusters(line).map(|(_, cells)| cells).sum()
}

fn cells(cluster: &str) -> u32 {
    if cluster.starts_with(char::is_control) {
        return 0;
    }
    match cluster.width() {
        0 => 0,
        1 => 1,
        _ => 2,
    }
}

#[cfg(test)]
mod tests {
    use super::{clusters, width};

    #[test]
    fn ascii_takes_one_cell_a_character() {
        assert_eq!(width("tx 3"), 4);
        assert_eq!(width(""), 0);
    }

    #[test]
    fn east_asian_wide_and_fullwidth_take_two_cells() {
        assert_eq!(width("中文"), 4);
        assert_eq!(width("한"), 2);
        assert_eq!(width("ｔｘ"), 4);
        assert_eq!(width("ｶ"), 1);
    }

    #[test]
    fn ambiguous_characters_take_one_cell() {
        assert_eq!(width("α→±"), 3);
    }

    #[test]
    fn a_combining_mark_belongs_to_the_character_before_it() {
        assert_eq!(width("e\u{301}"), 1);
        assert_eq!(
            clusters("e\u{301}x").collect::<Vec<_>>(),
            [("e\u{301}", 1), ("x", 1)]
        );
        assert_eq!(width("\u{301}"), 0);
    }

    #[test]
    fn emoji_take_two_cells() {
        assert_eq!(width("👍"), 2);
        assert_eq!(width("👍🏽"), 2);
        assert_eq!(width("👨\u{200d}👩\u{200d}👧"), 2);
        assert_eq!(width("🇩🇪"), 2);
        assert_eq!(width("☺\u{fe0f}"), 2);
        assert_eq!(width("1\u{fe0f}\u{20e3}"), 2);
    }

    #[test]
    fn text_presentation_takes_one_cell() {
        assert_eq!(width("☺"), 1);
        assert_eq!(width("⌚\u{fe0e}"), 1);
    }

    #[test]
    fn no_cluster_takes_more_than_two_cells() {
        assert_eq!(width("\u{17d8}"), 2);
    }

    #[test]
    fn controls_and_invisible_characters_take_no_cell() {
        assert_eq!(width("a\tb"), 2);
        assert_eq!(width("\r\n"), 0);
        assert_eq!(width("\u{1b}"), 0);
        assert_eq!(width("a\u{200b}b"), 2);
    }
}
