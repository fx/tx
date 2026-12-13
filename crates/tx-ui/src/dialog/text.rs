use unicode_segmentation::UnicodeSegmentation;

use crate::{Run, Variable, clusters, width};

pub const ELLIPSIS: &str = "…";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line {
    pub text: String,
}

impl Line {
    pub fn new(text: &str) -> Self {
        Self {
            text: text.to_owned(),
        }
    }

    pub fn typed(&mut self, typed: &str) -> bool {
        let printable: String = typed.chars().filter(|typed| !typed.is_control()).collect();
        self.text.push_str(&printable);
        !printable.is_empty()
    }

    pub fn backspace(&mut self) -> bool {
        let kept = self
            .text
            .grapheme_indices(true)
            .next_back()
            .map(|(at, _)| at);
        kept.inspect(|at| self.text.truncate(*at)).is_some()
    }
}

pub fn end(text: &str, columns: u32) -> String {
    if width(text) <= columns {
        return text.to_owned();
    }
    if columns == 0 {
        return String::new();
    }
    let mut kept = String::new();
    let mut used = 0;
    for (cluster, cells) in clusters(text) {
        if used + cells > columns - 1 {
            break;
        }
        used += cells;
        kept.push_str(cluster);
    }
    kept.push_str(ELLIPSIS);
    kept
}

pub fn padded(text: &str, columns: u32) -> String {
    let cut = end(text, columns);
    let spare = columns.saturating_sub(width(&cut));
    format!("{cut}{}", " ".repeat(spare as usize))
}

pub fn run(text: impl Into<String>, variable: Variable) -> Run {
    Run {
        text: text.into(),
        variable,
    }
}

pub fn runs_width(runs: &[Run]) -> u32 {
    runs.iter().map(|run| width(&run.text)).sum()
}

pub fn fitted(runs: Vec<Run>, columns: u32, tail: bool) -> Vec<Run> {
    if runs_width(&runs) <= columns {
        return runs;
    }
    if columns == 0 {
        return Vec::new();
    }
    let mut pieces: Vec<(String, Variable, u32)> = Vec::new();
    for run in &runs {
        for (cluster, cells) in clusters(&run.text) {
            pieces.push((cluster.to_owned(), run.variable, cells));
        }
    }
    if tail {
        pieces.reverse();
    }
    let mut kept = Vec::new();
    let mut used = 0;
    for piece in pieces {
        if used + piece.2 > columns - 1 {
            break;
        }
        used += piece.2;
        kept.push(piece);
    }
    let edge = kept.last().map_or(Variable::Content, |piece| piece.1);
    kept.push((ELLIPSIS.to_owned(), edge, 1));
    if tail {
        kept.reverse();
    }
    let mut joined: Vec<Run> = Vec::new();
    for (text, variable, _) in kept {
        match joined.last_mut() {
            Some(open) if open.variable == variable => open.text.push_str(&text),
            _ => joined.push(run(text, variable)),
        }
    }
    joined
}

#[cfg(test)]
mod tests {
    use super::{Line, end, fitted, padded, run, runs_width};
    use crate::Variable;

    #[test]
    fn typing_appends_only_printable_text_and_backspace_removes_one_cluster() {
        let mut line = Line::new("ma");
        assert!(line.typed("in"));
        assert!(!line.typed("\n\r\t"));
        assert!(line.typed("a\nb"));
        assert_eq!(line.text, "mainab");
        let mut accented = Line::new("e\u{301}");
        assert!(accented.backspace());
        assert_eq!(accented.text, "");
        assert!(!accented.backspace());
    }

    #[test]
    fn text_is_cut_at_its_end_and_padded_to_exactly_its_width() {
        assert_eq!(end("abcdef", 6), "abcdef");
        assert_eq!(end("abcdef", 4), "abc…");
        assert_eq!(end("abcdef", 0), "");
        assert_eq!(end("漢字漢字", 4), "漢…");
        assert_eq!(padded("ab", 4), "ab  ");
        assert_eq!(padded("漢字漢字", 4), "漢… ");
    }

    #[test]
    fn runs_keep_their_variables_when_they_are_cut() {
        let runs = vec![run("ab", Variable::Chrome), run("cdef", Variable::Content)];
        assert_eq!(runs_width(&runs), 6);
        assert_eq!(fitted(runs.clone(), 6, false), runs);
        assert_eq!(fitted(runs.clone(), 0, true), Vec::new());
        assert_eq!(
            fitted(runs.clone(), 4, false),
            vec![run("ab", Variable::Chrome), run("c…", Variable::Content)]
        );
        assert_eq!(
            fitted(runs.clone(), 2, false),
            vec![run("a…", Variable::Chrome)]
        );
        assert_eq!(
            fitted(runs.clone(), 3, true),
            vec![run("…ef", Variable::Content)]
        );
        assert_eq!(
            fitted(runs.clone(), 1, true),
            vec![run("…", Variable::Content)]
        );
    }
}
