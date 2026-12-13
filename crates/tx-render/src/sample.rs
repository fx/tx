const GLYPHS: &str =
    "tx 3 ABCDEFGHIJKLMNOPQRSTUVWXYZ abcdefghijklmnopqrstuvwxyz 0123456789 +-*/=<>()[]{}";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weight {
    Regular,
    Bold,
}

#[must_use]
pub fn row(index: u16, columns: u16) -> String {
    GLYPHS
        .chars()
        .cycle()
        .skip(usize::from(index))
        .take(usize::from(columns))
        .collect()
}

#[must_use]
pub fn weight(index: u16) -> Weight {
    if index.is_multiple_of(2) {
        Weight::Regular
    } else {
        Weight::Bold
    }
}

#[cfg(test)]
mod tests {
    use super::{GLYPHS, Weight, row, weight};

    #[test]
    fn a_row_fills_its_columns() {
        assert_eq!(row(0, 4), "tx 3");
        assert_eq!(row(0, 0), "");
        assert_eq!(row(3, 200).chars().count(), 200);
    }

    #[test]
    fn each_row_starts_one_glyph_later() {
        assert_eq!(row(1, 3), "x 3");
        assert_eq!(row(5, 3), "ABC");
    }

    #[test]
    fn rows_wrap_around_the_glyphs() {
        let length = u16::try_from(GLYPHS.chars().count()).unwrap_or(u16::MAX);
        assert_eq!(row(length, 4), "tx 3");
    }

    #[test]
    fn rows_alternate_regular_and_bold() {
        assert_eq!(weight(0), Weight::Regular);
        assert_eq!(weight(1), Weight::Bold);
        assert_eq!(weight(2), Weight::Regular);
    }
}
