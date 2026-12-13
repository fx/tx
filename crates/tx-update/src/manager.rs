use std::{
    env,
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
};

use serde_json::Value;
use tx_market::{Version, git::Environment};

use crate::{
    Outcome,
    programs::{Programs, text},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Manager {
    Mise,
    Npm,
}

type Installed = Vec<(String, Vec<(String, PathBuf)>)>;

fn absolute(environment: &Environment, key: &str) -> Option<PathBuf> {
    environment
        .get(key)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
}

const SYSTEM_INSTALLS: &str = "/usr/local/share/mise/installs";

fn mise_installs(environment: &Environment) -> Vec<PathBuf> {
    let user = absolute(environment, "MISE_INSTALLS_DIR")
        .or_else(|| absolute(environment, "MISE_DATA_DIR").map(|data| data.join("installs")))
        .or_else(|| absolute(environment, "XDG_DATA_HOME").map(|data| data.join("mise/installs")))
        .or_else(|| {
            absolute(environment, "HOME").map(|home| home.join(".local/share/mise/installs"))
        });
    let system = absolute(environment, "MISE_SYSTEM_INSTALLS_DIR")
        .or_else(|| absolute(environment, "MISE_SYSTEM_DATA_DIR").map(|data| data.join("installs")))
        .unwrap_or_else(|| PathBuf::from(SYSTEM_INSTALLS));
    let shared = environment
        .get("MISE_SHARED_INSTALL_DIRS")
        .into_iter()
        .flat_map(env::split_paths)
        .filter(|path| path.is_absolute());
    user.into_iter()
        .chain([system])
        .chain(shared)
        .filter_map(|store| fs::canonicalize(store).ok())
        .collect()
}

#[must_use]
pub fn recognize(location: &Path, environment: &Environment) -> Vec<Manager> {
    let npm = location
        .components()
        .any(|component| component.as_os_str() == "node_modules");
    let mise = mise_installs(environment)
        .iter()
        .any(|installs| location.starts_with(installs));
    [(npm, Manager::Npm), (mise, Manager::Mise)]
        .into_iter()
        .filter_map(|(recognized, manager)| recognized.then_some(manager))
        .collect()
}

fn entry(version: &Value, path: &Value) -> Option<(String, PathBuf)> {
    Some((version.as_str()?.to_owned(), PathBuf::from(path.as_str()?)))
}

impl Manager {
    fn program(self) -> &'static str {
        match self {
            Self::Mise => "mise",
            Self::Npm => "npm",
        }
    }

    fn listing(self) -> &'static [&'static str] {
        match self {
            Self::Mise => &["ls", "--json"],
            Self::Npm => &["ls", "--global", "--json", "--long", "--depth=0"],
        }
    }

    fn upgrade(self, tool: &str) -> Vec<String> {
        match self {
            Self::Mise => vec!["upgrade".to_owned(), tool.to_owned()],
            Self::Npm => vec![
                "install".to_owned(),
                "--global".to_owned(),
                format!("{tool}@latest"),
            ],
        }
    }

    fn unhurried(self) -> (&'static str, &'static str) {
        match self {
            Self::Mise => ("MISE_MINIMUM_RELEASE_AGE", "0"),
            Self::Npm => ("npm_config_min_release_age", "0"),
        }
    }

    fn installed(self, listing: &Value) -> Installed {
        let empty = serde_json::Map::new();
        match self {
            Self::Mise => listing
                .as_object()
                .unwrap_or(&empty)
                .iter()
                .map(|(tool, entries)| {
                    let entries = entries.as_array().map_or_else(Vec::new, |entries| {
                        entries
                            .iter()
                            .filter_map(|found| entry(&found["version"], &found["install_path"]))
                            .collect()
                    });
                    (tool.clone(), entries)
                })
                .collect(),
            Self::Npm => listing["dependencies"]
                .as_object()
                .unwrap_or(&empty)
                .iter()
                .map(|(package, found)| {
                    (
                        package.clone(),
                        entry(&found["version"], &found["path"])
                            .into_iter()
                            .collect(),
                    )
                })
                .collect(),
        }
    }

    fn command(self, arguments: &[String]) -> String {
        format!("`{} {}`", self.program(), arguments.join(" "))
    }

    fn interrogate(
        self,
        programs: &dyn Programs,
        environment: &Environment,
    ) -> Result<Installed, String> {
        let arguments: Vec<String> = self.listing().iter().map(|&part| part.to_owned()).collect();
        let command = self.command(&arguments);
        let arguments: Vec<&OsStr> = self.listing().iter().map(OsStr::new).collect();
        let output = match programs.run(OsStr::new(self.program()), &arguments, environment) {
            Ok(output) => output,
            Err(error) => return Err(format!("{command} could not be started: {error}")),
        };
        if !output.status.success() {
            return Err(format!("{command} failed: {}", text(&output)));
        }
        match serde_json::from_slice::<Value>(&output.stdout) {
            Ok(listing) => Ok(self.installed(&listing)),
            Err(error) => Err(format!("{command} printed no JSON listing: {error}")),
        }
    }
}

fn newest(versions: &[String]) -> Option<Version> {
    versions
        .iter()
        .filter_map(|version| Version::parse(version))
        .max_by(Version::precedence)
}

fn versions(installed: &Installed, tool: &str) -> Option<Vec<String>> {
    installed
        .iter()
        .find(|(name, _)| name == tool)
        .map(|(_, entries)| entries.iter().map(|(version, _)| version.clone()).collect())
}

fn owner(installed: &Installed, location: &Path) -> Option<(String, Vec<String>)> {
    installed
        .iter()
        .find(|(_, entries)| {
            entries.iter().any(|(_, path)| {
                fs::canonicalize(path).is_ok_and(|path| location.starts_with(path))
            })
        })
        .map(|(tool, entries)| {
            (
                tool.clone(),
                entries.iter().map(|(version, _)| version.clone()).collect(),
            )
        })
}

pub fn delegate(
    managers: &[Manager],
    programs: &dyn Programs,
    location: &Path,
    environment: &Environment,
    running: &str,
) -> Outcome {
    let names: Vec<&str> = managers.iter().map(|manager| manager.program()).collect();
    let mut claimed = None;
    for &manager in managers {
        let program = manager.program();
        match manager.interrogate(programs, environment) {
            Ok(installed) => {
                claimed = owner(&installed, location).map(|found| (manager, found));
                if claimed.is_some() {
                    break;
                }
            }
            Err(message) => {
                return Outcome::Failed(format!(
                    "{program} could not be asked which tool owns {}: {message}; tx does not replace a file that {program} manages",
                    location.display()
                ));
            }
        }
    }
    let Some((manager, (tool, before))) = claimed else {
        return Outcome::Failed(format!(
            "{} reports no tool that owns {}; tx does not replace a file that {} manages",
            names.join(" and "),
            location.display(),
            names.join(" or ")
        ));
    };
    let program = manager.program();
    let tool = tool.as_str();
    let arguments = manager.upgrade(tool);
    let command = manager.command(&arguments);
    let (key, value) = manager.unhurried();
    let upgraded = programs.run(
        OsStr::new(program),
        &arguments.iter().map(OsStr::new).collect::<Vec<_>>(),
        &environment.clone().with(key, value),
    );
    let output = match upgraded {
        Ok(output) => output,
        Err(error) => return Outcome::Failed(format!("{command} could not be started: {error}")),
    };
    let printed = text(&output);
    if !output.status.success() {
        return Outcome::Failed(format!(
            "{command} failed with {}: {printed}",
            output.status
        ));
    }
    let mut lines = vec![format!("{command} printed:")];
    lines.extend(printed.lines().map(|line| format!("  {line}")));
    let after = manager
        .interrogate(programs, environment)
        .ok()
        .and_then(|installed| versions(&installed, tool));
    let Some(after) = after else {
        lines.push(format!(
            "the versions {program} installed could not be read afterwards, so nothing newer was observed"
        ));
        return Outcome::Nothing(lines);
    };
    let newest = newest(&after);
    if let Some(newest) = &newest
        && Version::parse(running).is_some_and(|running| newest.precedence(&running).is_gt())
        && !before
            .iter()
            .filter_map(|version| Version::parse(version))
            .any(|version| version.precedence(newest).is_eq())
    {
        return Outcome::Applied(format!("updated to {newest} by {command}"), lines);
    }
    lines.push(format!(
        "{command} installed nothing newer; {program} reports {}",
        if after.is_empty() {
            "no installed version".to_owned()
        } else {
            after.join(", ")
        }
    ));
    Outcome::Nothing(lines)
}
