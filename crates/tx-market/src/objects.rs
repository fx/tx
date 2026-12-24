use std::path::Path;

use crate::git::{self, Environment, Git};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lookup {
    File(Vec<u8>),
    Absent,
    Outside,
    Other,
}

fn parse(printed: &[u8]) -> Lookup {
    let end = printed
        .iter()
        .position(|byte| *byte == b'\n')
        .unwrap_or(printed.len());
    let (header, rest) = printed.split_at(end);
    let header = String::from_utf8_lossy(header);
    let words: Vec<&str> = header.split(' ').collect();
    match words[..] {
        ["symlink", _] => Lookup::Outside,
        [_, "tree", _] => Lookup::Other,
        [_, "blob", size] => size
            .parse::<usize>()
            .ok()
            .and_then(|size| rest.get(1..=size))
            .map_or(Lookup::Absent, |bytes| Lookup::File(bytes.to_vec())),
        _ => Lookup::Absent,
    }
}

pub fn look_up(
    git: &dyn Git,
    directory: &Path,
    environment: &Environment,
    commit: &str,
    path: &str,
) -> Result<Lookup, String> {
    git::ask(
        git,
        directory,
        &git::args(&["cat-file", "--batch", "--follow-symlinks"]),
        environment,
        format!("{commit}:{path}\n").as_bytes(),
    )
    .map(|printed| parse(&printed))
}
