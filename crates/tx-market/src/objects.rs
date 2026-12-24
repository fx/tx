use std::path::Path;

use crate::git::{self, Environment, Git};

const LINKS: usize = 40;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lookup {
    File(Vec<u8>),
    Absent,
    Outside,
    Other,
}

fn reversed(path: &str) -> impl Iterator<Item = String> {
    path.split('/').rev().map(str::to_owned)
}

pub fn look_up(
    git: &dyn Git,
    directory: &Path,
    environment: &Environment,
    commit: &str,
    path: &str,
) -> Result<Lookup, String> {
    let literal = environment.clone().with("GIT_LITERAL_PATHSPECS", "1");
    let print = |arguments: &[&str]| git::ask(git, directory, &git::args(arguments), &literal);
    let mut trees = vec![commit.to_owned()];
    let mut file = None;
    let mut links = 0;
    let mut pending: Vec<String> = reversed(path).collect();
    while let Some(part) = pending.pop() {
        if file.is_some() {
            return Ok(Lookup::Absent);
        }
        if matches!(part.as_str(), "" | ".") {
            continue;
        }
        if part == ".." {
            trees.pop();
        }
        let Some(tree) = trees.last() else {
            return Ok(Lookup::Outside);
        };
        if part == ".." {
            continue;
        }
        let listed = print(&["ls-tree", "-z", tree, "--", &part])?;
        let listed = String::from_utf8_lossy(&listed);
        let mut words = listed.split([' ', '\t']);
        let mode = words.next().unwrap_or_default();
        let object = words.nth(1).unwrap_or_default().to_owned();
        match mode {
            "040000" => trees.push(object),
            "120000" if links < LINKS => {
                links += 1;
                let target = print(&["cat-file", "blob", &object])?;
                let target = String::from_utf8_lossy(&target);
                if target.starts_with('/') {
                    return Ok(Lookup::Outside);
                }
                pending.extend(reversed(&target));
            }
            _ if mode.starts_with("100") => file = Some(object),
            _ => return Ok(Lookup::Absent),
        }
    }
    file.map_or(Ok(Lookup::Other), |object| {
        print(&["cat-file", "blob", &object]).map(Lookup::File)
    })
}
