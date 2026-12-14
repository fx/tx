use crate::{Size, Spot};

pub const ADDRESS_CELLS: u16 = 16;
pub const ENTER: &str = "Enter ";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddressLine {
    pub row: u16,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Destinations {
    pub pointer: Option<String>,
    pub focus: Option<String>,
    pub lines: Vec<AddressLine>,
}

fn leading(address: &str) -> &str {
    let end = if let Some(rest) = address.strip_prefix("mailto:") {
        "mailto:".len() + rest.find('?').unwrap_or(rest.len())
    } else {
        address.find("://").map_or(address.len(), |at| {
            let host = at + "://".len();
            address
                .get(host..)
                .and_then(|rest| rest.find(['/', '?', '#']))
                .map_or(address.len(), |end| host + end)
        })
    };
    address.get(..end).unwrap_or(address)
}

#[must_use]
pub fn shortened(address: &str, cells: usize) -> String {
    if address.chars().count() <= cells {
        return address.to_owned();
    }
    let kept = cells.saturating_sub(1);
    let lead = leading(address);
    let count = lead.chars().count();
    if count < cells {
        let mut shown: String = address.chars().take(kept).collect();
        shown.push('…');
        return shown;
    }
    let mut shown = String::from('…');
    shown.extend(lead.chars().skip(count - kept));
    shown
}

fn single(rows: u16, row: Option<u16>) -> u16 {
    let bottom = rows - 1;
    if row == Some(bottom) { 0 } else { bottom }
}

#[must_use]
pub fn destinations(
    size: Size,
    at: Option<Spot>,
    under: Option<&str>,
    focused: Option<&str>,
) -> Destinations {
    let rows = size.rows;
    let row = at.map(|spot| spot.row);
    let pointer = under.filter(|_| rows > 0 && row.is_some() && size.columns >= ADDRESS_CELLS);
    let enter = u16::try_from(ENTER.len()).unwrap_or(u16::MAX);
    let wide = size.columns >= ADDRESS_CELLS.saturating_add(enter);
    let mut focus = focused.filter(|_| rows > 0 && wide);
    let lower = rows.saturating_sub(2);
    if pointer.is_some() && row.is_some_and(|row| row >= lower && row <= 1) {
        focus = None;
    }
    let columns = usize::from(size.columns);
    let pointer_line = |row| AddressLine {
        row,
        text: shortened(pointer.unwrap_or_default(), columns),
    };
    let focus_line = |row| AddressLine {
        row,
        text: format!(
            "{ENTER}{}",
            shortened(focus.unwrap_or_default(), columns - ENTER.len())
        ),
    };
    let lines = match (pointer, focus) {
        (Some(_), Some(_)) => {
            let top = if row.is_some_and(|row| row >= lower) {
                0
            } else {
                lower
            };
            vec![focus_line(top), pointer_line(top + 1)]
        }
        (Some(_), None) => vec![pointer_line(single(rows, row))],
        (None, Some(_)) => vec![focus_line(single(rows, row))],
        (None, None) => Vec::new(),
    };
    Destinations {
        pointer: pointer.map(str::to_owned),
        focus: focus.map(str::to_owned),
        lines,
    }
}

#[cfg(test)]
mod tests {
    use super::{AddressLine, Destinations, destinations, shortened};
    use crate::{Size, Spot};

    #[test]
    fn a_long_address_keeps_its_leading_part_or_the_end_of_it() {
        let cases = [
            (
                "https://docs.example.com/guides/getting-started",
                30,
                "https://docs.example.com/guid…",
            ),
            (
                "https://docs.example.com/guides/getting-started",
                47,
                "https://docs.example.com/guides/getting-started",
            ),
            (
                "https://docs.example.com/guides/getting-started",
                46,
                "https://docs.example.com/guides/getting-start…",
            ),
            (
                "https://docs.example.com/guides/getting-started",
                26,
                "https://docs.example.com/…",
            ),
            (
                "https://docs.example.com/guides/getting-started",
                25,
                "https://docs.example.com…",
            ),
            (
                "https://docs.example.com/guides/getting-started",
                24,
                "…ttps://docs.example.com",
            ),
            (
                "https://docs.example.com/guides/getting-started",
                16,
                "…ocs.example.com",
            ),
            (
                "https://example.com.attacker.example/login",
                20,
                "…om.attacker.example",
            ),
            ("https://example.org/b", 20, "https://example.org…"),
            ("https://example.org/b", 21, "https://example.org/b"),
            ("https://example.org/b", 19, "…ttps://example.org"),
            (
                "http://example.com:8080/path",
                24,
                "http://example.com:8080…",
            ),
            (
                "http://example.com:8080/path",
                23,
                "…ttp://example.com:8080",
            ),
            ("https://example.com?q=1#x", 20, "https://example.com…"),
            (
                "https://example.com#section-two",
                20,
                "https://example.com…",
            ),
            (
                "mailto:someone@example.com?subject=Hello",
                30,
                "mailto:someone@example.com?su…",
            ),
            (
                "mailto:someone@example.com?subject=Hello",
                27,
                "mailto:someone@example.com…",
            ),
            (
                "mailto:someone@example.com?subject=Hello",
                26,
                "…ailto:someone@example.com",
            ),
            ("mailto:someone@example.com", 16, "…one@example.com"),
            (
                "mailto:someone@example.com",
                26,
                "mailto:someone@example.com",
            ),
            (
                "https://averyveryverylonghost.example",
                16,
                "…onghost.example",
            ),
            ("no scheme separator at all here", 16, "…tor at all here"),
        ];
        for (address, cells, shown) in cases {
            assert_eq!(shortened(address, cells), shown, "{address} in {cells}");
            assert!(shortened(address, cells).chars().count() <= cells);
        }
    }

    fn size(columns: u16, rows: u16) -> Size {
        Size { columns, rows }
    }

    fn at(row: u16) -> Spot {
        Spot { column: 3, row }
    }

    fn rows(found: &Destinations) -> Vec<(u16, &str)> {
        found
            .lines
            .iter()
            .map(|line| (line.row, line.text.as_str()))
            .collect()
    }

    const A: &str = "https://example.com/a";
    const B: &str = "https://example.org/b";

    #[test]
    fn both_lines_take_the_bottom_two_rows_or_the_top_two_while_the_pointer_is_on_one_of_them() {
        let both = |rows, row| destinations(size(40, rows), Some(at(row)), Some(B), Some(A));
        let shown = [(8, B), (9, &*format!("Enter {A}"))];
        let lower = both(10, 4);
        assert_eq!(rows(&lower), [(8, shown[1].1), (9, B)]);
        assert_eq!(lower.pointer.as_deref(), Some(B));
        assert_eq!(lower.focus.as_deref(), Some(A));
        assert_eq!(rows(&both(10, 0)), [(8, shown[1].1), (9, B)]);
        assert_eq!(rows(&both(10, 1)), [(8, shown[1].1), (9, B)]);
        assert_eq!(rows(&both(10, 8)), [(0, shown[1].1), (1, B)]);
        assert_eq!(rows(&both(10, 9)), [(0, shown[1].1), (1, B)]);
        assert_eq!(rows(&both(4, 2)), [(0, shown[1].1), (1, B)]);
        assert_eq!(rows(&both(4, 1)), [(2, shown[1].1), (3, B)]);
        assert_eq!(rows(&both(3, 0)), [(1, shown[1].1), (2, B)]);
        assert_eq!(rows(&both(3, 2)), [(0, shown[1].1), (1, B)]);
        assert_eq!(shown[0], (8, B));
    }

    #[test]
    fn on_a_row_of_both_pairs_only_the_pointer_line_is_shown() {
        let both = |rows, row| destinations(size(40, rows), Some(at(row)), Some(B), Some(A));
        for (screen, row, placed) in [(3, 1, 2), (2, 0, 1), (2, 1, 0), (1, 0, 0)] {
            let found = both(screen, row);
            assert_eq!(
                rows(&found),
                [(placed, B)],
                "{screen} rows, pointer on {row}"
            );
            assert_eq!(found.focus, None);
            assert_eq!(found.pointer.as_deref(), Some(B));
        }
    }

    #[test]
    fn a_single_line_takes_the_bottom_row_or_the_top_row_while_the_pointer_is_on_it() {
        let pointed = |rows, row| destinations(size(40, rows), Some(at(row)), Some(B), None);
        assert_eq!(rows(&pointed(10, 3)), [(9, B)]);
        assert_eq!(rows(&pointed(10, 9)), [(0, B)]);
        assert_eq!(rows(&pointed(1, 0)), [(0, B)]);
        let focused = |rows, at| destinations(size(40, rows), at, None, Some(A));
        let enter = format!("Enter {A}");
        assert_eq!(rows(&focused(10, None)), [(9, enter.as_str())]);
        assert_eq!(rows(&focused(10, Some(at(9)))), [(0, enter.as_str())]);
        assert_eq!(rows(&focused(10, Some(at(0)))), [(9, enter.as_str())]);
        assert_eq!(rows(&focused(1, Some(at(0)))), [(0, enter.as_str())]);
        assert_eq!(focused(10, None).pointer, None);
        assert_eq!(
            destinations(size(40, 10), None, Some(B), None),
            Destinations::default()
        );
        assert_eq!(
            destinations(size(40, 0), Some(at(0)), Some(B), Some(A)),
            Destinations::default()
        );
    }

    #[test]
    fn a_line_needs_sixteen_cells_for_the_address() {
        let both = |columns| destinations(size(columns, 10), Some(at(4)), Some(B), Some(A));
        assert_eq!(rows(&both(15)), []);
        assert_eq!(rows(&both(16)), [(9, "…s://example.org")]);
        assert_eq!(both(16).focus, None);
        assert_eq!(rows(&both(21)), [(9, B)]);
        assert_eq!(rows(&both(22)), [(8, "Enter …s://example.com"), (9, B)]);
        assert_eq!(both(22).focus.as_deref(), Some(A));
        assert_eq!(
            destinations(size(20, 10), Some(at(4)), Some(B), None).lines,
            [AddressLine {
                row: 9,
                text: String::from("https://example.org…")
            }]
        );
    }
}
