use std::path::Path;

use crate::{
    git::{self, Environment, Git},
    library::BOUND,
};

const LINKS: usize = 40;
const TARGET: usize = 4096;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lookup {
    File(Vec<u8>),
    Absent,
    Outside,
    Other,
    Large,
    Unbrought,
}

impl Lookup {
    pub fn contents(self) -> Result<Vec<u8>, &'static str> {
        Err(match self {
            Self::File(bytes) => return Ok(bytes),
            Self::Absent => "does not resolve to a file",
            Self::Outside => "resolves outside the marketplace",
            Self::Other => "is not a regular file",
            Self::Large => "is larger than 8 MiB",
            Self::Unbrought => {
                "was not brought when the marketplace was added; remove it and add it again with `tx marketplace add --full`"
            }
        })
    }
}

pub struct Tree<'a> {
    pub git: &'a dyn Git,
    pub directory: &'a Path,
    pub environment: &'a Environment,
    pub commit: &'a str,
}

enum Found {
    Object(String),
    Unread(String),
    Not(Lookup),
}

fn reversed(path: &str) -> impl Iterator<Item = String> {
    path.split('/').rev().map(str::to_owned)
}

impl Tree<'_> {
    fn print(&self, arguments: &[&str]) -> Result<Vec<u8>, String> {
        let literal = self.environment.clone().with("GIT_LITERAL_PATHSPECS", "1");
        git::ask(self.git, self.directory, &git::args(arguments), &literal)
    }

    fn size(&self, object: &str) -> Result<usize, String> {
        let printed = self.print(&["cat-file", "-s", object])?;
        let size = String::from_utf8_lossy(&printed).trim().parse();
        Ok(size.unwrap_or(usize::MAX))
    }

    fn resolve(&self, path: &str) -> Result<Found, String> {
        let mut trees = vec![self.commit.to_owned()];
        let mut file = None;
        let mut links = 0;
        let mut pending: Vec<String> = reversed(path).collect();
        while let Some(part) = pending.pop() {
            if file.is_some() {
                return Ok(Found::Not(Lookup::Absent));
            }
            if matches!(part.as_str(), "" | ".") {
                continue;
            }
            if part == ".." {
                trees.pop();
            }
            let Some(tree) = trees.last() else {
                return Ok(Found::Not(Lookup::Outside));
            };
            if part == ".." {
                continue;
            }
            let listed = self.print(&["ls-tree", "-z", tree, "--", &part])?;
            let listed = String::from_utf8_lossy(&listed);
            let mut words = listed.split([' ', '\t']);
            let mode = words.next().unwrap_or_default();
            let object = words.nth(1).unwrap_or_default().to_owned();
            match mode {
                "040000" => trees.push(object),
                "120000" if links < LINKS => {
                    links += 1;
                    match self.size(&object) {
                        Ok(size) if size > TARGET => return Ok(Found::Not(Lookup::Absent)),
                        Ok(_) => {}
                        Err(message) => return Ok(Found::Unread(message)),
                    }
                    let target = self.print(&["cat-file", "blob", &object])?;
                    let Ok(target) = String::from_utf8(target) else {
                        return Ok(Found::Not(Lookup::Absent));
                    };
                    if target.starts_with('/') {
                        return Ok(Found::Not(Lookup::Outside));
                    }
                    pending.extend(reversed(&target));
                }
                _ if mode.starts_with("100") => file = Some(object),
                _ => return Ok(Found::Not(Lookup::Absent)),
            }
        }
        Ok(file.map_or(Found::Not(Lookup::Other), Found::Object))
    }

    pub fn look_up(&self, path: &str) -> Result<Lookup, String> {
        match self.resolve(path)? {
            Found::Object(object) => self.print(&["cat-file", "blob", &object]).map(Lookup::File),
            Found::Unread(message) => Err(message),
            Found::Not(lookup) => Ok(lookup),
        }
    }

    pub fn look_up_within(&self, path: &str) -> Result<Lookup, String> {
        let object = match self.resolve(path)? {
            Found::Object(object) => object,
            Found::Unread(_) => return Ok(Lookup::Unbrought),
            Found::Not(lookup) => return Ok(lookup),
        };
        match self.size(&object) {
            Ok(size) if size > BOUND => Ok(Lookup::Large),
            Ok(_) => self.print(&["cat-file", "blob", &object]).map(Lookup::File),
            Err(_) => Ok(Lookup::Unbrought),
        }
    }
}
