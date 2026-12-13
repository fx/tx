use std::ffi::OsStr;

use tx_market::git::{
    self, Environment, SystemGit, remote_environment, supports_reduced_retrieval,
};

use crate::support::{Response, Sandbox, Scripted};

fn ssh_command(environment: &Environment) -> Option<&str> {
    environment.get("GIT_SSH_COMMAND").and_then(OsStr::to_str)
}

#[test]
fn remote_operations_never_prompt() {
    let sandbox = Sandbox::new();
    let base = sandbox.environment();
    let remote = remote_environment(&SystemGit, &sandbox.path("work"), &base);
    assert_eq!(remote.get("GIT_TERMINAL_PROMPT"), Some(OsStr::new("0")));
    assert_eq!(ssh_command(&remote), Some("ssh -o BatchMode=yes"));
    assert_eq!(base.get("GIT_TERMINAL_PROMPT"), None);
}

#[test]
fn a_configured_ssh_command_is_used_as_it_stands() {
    let sandbox = Sandbox::new();
    let work = sandbox.path("work");
    let configured = [
        sandbox.environment().with("GIT_SSH_COMMAND", "ssh -i key"),
        sandbox.environment().with("GIT_SSH", "/usr/bin/ssh"),
        sandbox
            .environment()
            .with("GIT_CONFIG_COUNT", "2")
            .with("GIT_CONFIG_KEY_0", "user.name")
            .with("GIT_CONFIG_VALUE_0", "x")
            .with("GIT_CONFIG_KEY_1", "CORE.SSHCOMMAND")
            .with("GIT_CONFIG_VALUE_1", "ssh -i key"),
    ];
    for environment in configured {
        let remote = remote_environment(&SystemGit, &work, &environment);
        assert_eq!(ssh_command(&remote), ssh_command(&environment));
        assert_eq!(remote.get("GIT_TERMINAL_PROMPT"), Some(OsStr::new("0")));
    }
    sandbox.write("gitconfig", "[core]\n\tsshCommand = ssh -i global\n");
    let remote = remote_environment(&SystemGit, &work, &sandbox.environment());
    assert_eq!(ssh_command(&remote), None);
}

#[test]
fn unusable_configuration_does_not_count_as_configured() {
    let sandbox = Sandbox::new();
    let work = sandbox.path("work");
    let unusable = [
        sandbox.environment().with("GIT_SSH_COMMAND", ""),
        sandbox.environment().with("GIT_CONFIG_COUNT", "many"),
        sandbox
            .environment()
            .with("GIT_CONFIG_COUNT", "1")
            .with("GIT_CONFIG_KEY_0", "core.editor"),
    ];
    for environment in unusable {
        let remote = remote_environment(&SystemGit, &work, &environment);
        assert_eq!(ssh_command(&remote), Some("ssh -o BatchMode=yes"));
    }
    sandbox.git(&work, &["init", "--quiet"]);
    sandbox.git(&work, &["config", "core.sshCommand", "ssh -i local"]);
    let remote = remote_environment(&SystemGit, &work, &sandbox.environment());
    assert_eq!(ssh_command(&remote), Some("ssh -o BatchMode=yes"));
}

#[test]
fn reduced_retrieval_needs_a_recent_git() {
    let sandbox = Sandbox::new();
    let work = sandbox.path("work");
    let environment = sandbox.environment();
    assert!(supports_reduced_retrieval(&SystemGit, &work, &environment));
    let old = Scripted::new(vec![(
        vec!["version"],
        Response::Print("git version 2.20.1\n"),
    )]);
    assert!(!supports_reduced_retrieval(&old, &work, &environment));
    let odd = Scripted::new(vec![(vec!["version"], Response::Print("unexpected"))]);
    assert!(!supports_reduced_retrieval(&odd, &work, &environment));
    let broken = Scripted::new(vec![(vec!["version"], Response::Fail(""))]);
    assert!(!supports_reduced_retrieval(&broken, &work, &environment));
}

#[test]
fn git_failures_are_reported() {
    let sandbox = Sandbox::new();
    let work = sandbox.path("work");
    let missing = sandbox.environment().with("PATH", sandbox.path("empty"));
    let error =
        git::run(&SystemGit, &work, &git::args(&["version"]), &missing).expect_err("no git");
    assert!(error.starts_with("git could not be started"), "{error}");
    let silent = Scripted::new(vec![(vec!["status"], Response::Fail(""))]);
    let error = git::run(
        &silent,
        &work,
        &git::args(&["status"]),
        &sandbox.environment(),
    )
    .expect_err("a failure");
    assert!(error.starts_with("git failed with"), "{error}");
    let unstartable = Scripted::new(vec![(vec!["status"], Response::Unstartable)]);
    let error = git::run(
        &unstartable,
        &work,
        &git::args(&["status"]),
        &sandbox.environment(),
    )
    .expect_err("a failure");
    assert_eq!(error, "git could not be started: not startable");
}

#[test]
fn environments_are_built_from_pairs() {
    let environment: Environment = [("A", "1"), ("B", "2")].into_iter().collect();
    assert_eq!(environment.get("A"), Some(OsStr::new("1")));
    assert_eq!(environment.iter().count(), 2);
}
