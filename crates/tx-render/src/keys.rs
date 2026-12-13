#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reserved {
    Quit,
}

#[must_use]
pub fn reserved(key: &str, modified: bool) -> Option<Reserved> {
    match (key, modified) {
        ("f10", false) => Some(Reserved::Quit),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{Reserved, reserved};

    #[test]
    fn f10_quits() {
        assert_eq!(reserved("f10", false), Some(Reserved::Quit));
    }

    #[test]
    fn f10_with_a_modifier_is_not_reserved() {
        assert_eq!(reserved("f10", true), None);
    }

    #[test]
    fn other_keys_are_not_reserved() {
        assert_eq!(reserved("q", false), None);
        assert_eq!(reserved("f1", false), None);
        assert_eq!(reserved("escape", false), None);
    }
}
