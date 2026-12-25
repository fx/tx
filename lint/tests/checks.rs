use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use jsonc_parser::{ParseOptions, parse_to_serde_value};
use serde_json::Value;
use tempfile::TempDir;
use tx_lint::{USAGE, Verdict, run};

const CLASSES: &str = r#"
source = ["**/*.rs"]
rejected-fixture = ["fixtures/**"]
configuration = ["Cargo.toml", "*/Cargo.toml", ".github/workflows/*.yml", "lint/**"]
documentation = ["**/*.md"]
asset = ["assets/**"]

[[excluded]]
reason = "awaiting removal"
files = ["old/legacy.rs"]
"#;

struct Repository {
    directory: TempDir,
}

impl Repository {
    fn bare() -> Self {
        Self {
            directory: tempfile::tempdir().expect("a temporary directory"),
        }
    }

    fn new() -> Self {
        let repository = Self::bare();
        let status = Command::new("git")
            .args(["init", "--quiet"])
            .current_dir(repository.root())
            .status()
            .expect("git runs");
        assert!(status.success());
        repository
    }

    fn with_rules() -> Self {
        let repository = Self::new();
        let lint = Path::new(env!("CARGO_MANIFEST_DIR"));
        repository.copy(&lint.join("sgconfig.yml"), "lint/sgconfig.yml");
        for rule in fs::read_dir(lint.join("rules")).expect("the rules directory") {
            let rule = rule.expect("a rule").path();
            let name = rule.file_name().expect("a file name").to_string_lossy();
            repository.copy(&rule, &format!("lint/rules/{name}"));
        }
        repository.write("lint/files.toml", CLASSES)
    }

    fn root(&self) -> &Path {
        self.directory.path()
    }

    fn path(&self, relative: &str) -> PathBuf {
        let path = self.root().join(relative);
        let parent = path.parent().expect("a parent directory");
        fs::create_dir_all(parent).expect("the parent directory is created");
        path
    }

    fn write(self, relative: &str, text: &str) -> Self {
        fs::write(self.path(relative), text).expect("the file is written");
        self
    }

    fn copy(&self, from: &Path, relative: &str) {
        fs::copy(from, self.path(relative)).expect("the file is copied");
    }

    fn check(&self, name: &str) -> (Verdict, String) {
        let (verdict, lines) = run(&[name.to_owned()], self.root());
        (verdict, lines.join("\n"))
    }
}

fn workspace(members: &str) -> Repository {
    Repository::new().write(
        "Cargo.toml",
        &format!(
            "[workspace]\nresolver = \"3\"\nmembers = [{members}]\n\n[workspace.lints.rust]\nunsafe_code = \"deny\"\n"
        ),
    )
}

fn package(repository: Repository, name: &str, extra: &str) -> Repository {
    repository
        .write(
            &format!("{name}/Cargo.toml"),
            &format!(
                "[package]\nname = \"{name}\"\nversion = \"0.0.0\"\nedition = \"2024\"\n{extra}"
            ),
        )
        .write(&format!("{name}/src/lib.rs"), "")
}

#[test]
fn verdicts_map_to_exit_codes() {
    assert_eq!(Verdict::Pass.code(), 0);
    assert_eq!(Verdict::Fail.code(), 1);
    assert_eq!(Verdict::Error.code(), 2);
}

#[test]
fn exactly_one_check_must_be_named() {
    let repository = Repository::new();
    let (verdict, lines) = run(&[], repository.root());
    assert_eq!(verdict, Verdict::Error);
    assert_eq!(lines, [format!("tx-lint: {USAGE}")]);
    let both = ["files".to_owned(), "comments".to_owned()];
    assert_eq!(run(&both, repository.root()).0, Verdict::Error);
}

#[test]
fn an_unknown_check_is_an_error() {
    let (verdict, report) = Repository::new().check("spelling");
    assert_eq!(verdict, Verdict::Error);
    assert!(report.contains("unknown check `spelling`"));
}

#[test]
fn every_file_is_classified_once() {
    let repository = Repository::new()
        .write("lint/files.toml", CLASSES)
        .write("src/main.rs", "fn main() {}\n")
        .write("README.md", "# Readme\n")
        .write("old/legacy.rs", "fn legacy() {}\n");
    assert_eq!(repository.check("files"), (Verdict::Pass, String::new()));
}

#[test]
fn a_classification_needs_no_exclusions() {
    let classes = &CLASSES[..CLASSES.find("[[excluded]]").expect("an exclusion")];
    let repository = Repository::new()
        .write("lint/files.toml", classes)
        .write("src/main.rs", "fn main() {}\n");
    assert_eq!(repository.check("files"), (Verdict::Pass, String::new()));
}

#[test]
fn a_file_in_an_unclassified_language_fails() {
    let repository = Repository::new()
        .write("lint/files.toml", CLASSES)
        .write("old/legacy.rs", "")
        .write("tools/release.sh", "echo release\n");
    let (verdict, report) = repository.check("files");
    assert_eq!(verdict, Verdict::Fail);
    assert_eq!(
        report,
        "tools/release.sh: not classified in lint/files.toml"
    );
}

#[test]
fn a_file_in_several_classes_fails() {
    let classes = CLASSES.replace(
        "[[excluded]]",
        "[[excluded]]\nreason = \"unused\"\nfiles = []\n\n[[excluded]]",
    );
    let everywhere = classes
        .replace("[\"**/*.rs\"]", "[\"**/*.rs\", \"both/*\"]")
        .replace("[\"fixtures/**\"]", "[\"both/*\"]")
        .replace("\"lint/**\"]", "\"lint/**\", \"both/*\"]")
        .replace("[\"**/*.md\"]", "[\"both/*\"]")
        .replace("[\"assets/**\"]", "[\"both/*\"]");
    let repository = Repository::new()
        .write("lint/files.toml", &everywhere)
        .write("old/legacy.rs", "")
        .write("both/file", "");
    let (verdict, report) = repository.check("files");
    assert_eq!(verdict, Verdict::Fail);
    assert_eq!(
        report,
        "both/file: classified as source and rejected fixture and configuration and documentation and asset"
    );
}

#[test]
fn an_exclusion_names_an_existing_file_and_a_reason() {
    let classes = CLASSES
        .replace("\"awaiting removal\"", "\" \"")
        .replace("[\"old/legacy.rs\"]", "[\"old/legacy.rs\", \"old\"]");
    let repository = Repository::new()
        .write("lint/files.toml", &classes)
        .write("old/legacy.rs", "");
    let (verdict, report) = repository.check("files");
    assert_eq!(verdict, Verdict::Fail);
    assert_eq!(
        report,
        [
            "old/legacy.rs: excluded without a reason",
            "old: excluded without a reason",
            "old: excluded, but no such file exists",
        ]
        .join("\n")
    );
}

#[test]
fn the_classification_must_exist_and_parse() {
    let (verdict, report) = Repository::new().check("files");
    assert_eq!(verdict, Verdict::Error);
    assert!(report.starts_with("tx-lint: "));

    let unknown = Repository::new().write("lint/files.toml", "scripts = []\n");
    assert_eq!(unknown.check("files").0, Verdict::Error);

    let invalid = CLASSES.replace("[\"assets/**\"]", "[\"assets/[\"]");
    let broken = Repository::new().write("lint/files.toml", &invalid);
    assert_eq!(broken.check("files").0, Verdict::Error);
}

#[test]
fn files_are_listed_from_git() {
    let repository = Repository::bare().write("lint/files.toml", CLASSES);
    let (verdict, report) = repository.check("files");
    assert_eq!(verdict, Verdict::Error);
    assert!(report.contains("git ls-files failed"));
}

#[test]
fn a_comment_fails_and_names_the_file_and_line() {
    let repository = Repository::with_rules().write("old/legacy.rs", "").write(
        "src/lib.rs",
        "pub fn f() {}\n\n/// Documented.\npub fn g() {}\n",
    );
    let (verdict, report) = repository.check("comments");
    assert_eq!(verdict, Verdict::Fail);
    assert!(report.starts_with("src/lib.rs:3:1: error[comment-syntax]"));
}

#[test]
fn a_comment_marker_inside_a_string_is_not_a_comment() {
    let repository = Repository::with_rules().write("old/legacy.rs", "").write(
        "src/lib.rs",
        "pub const ADDRESS: &str = \"https://example.com\";\n",
    );
    assert_eq!(repository.check("comments"), (Verdict::Pass, String::new()));
}

#[test]
fn a_new_file_under_an_old_directory_is_checked() {
    let repository = Repository::with_rules()
        .write("old/legacy.rs", "fn legacy() {} // awaiting removal\n")
        .write("old/new.rs", "fn new() {} // added beside it\n");
    let (verdict, report) = repository.check("comments");
    assert_eq!(verdict, Verdict::Fail);
    assert!(report.starts_with("old/new.rs:1:13: error[comment-syntax]"));
    assert!(!report.contains("legacy"));
}

#[test]
fn fixtures_and_excluded_files_are_not_scanned() {
    let repository = Repository::with_rules()
        .write("old/legacy.rs", "// excluded\n")
        .write("fixtures/comment.rs", "// rejected fixture\n");
    assert_eq!(repository.check("comments"), (Verdict::Pass, String::new()));
    assert_eq!(repository.check("rules"), (Verdict::Pass, String::new()));
}

#[test]
fn a_misplaced_expect_fails_the_project_rules() {
    let repository = Repository::with_rules().write("old/legacy.rs", "").write(
        "src/lib.rs",
        "#[expect(dead_code, reason = \"example\")]\nmod inner {\n    fn f() {}\n}\n",
    );
    let (verdict, report) = repository.check("rules");
    assert_eq!(verdict, Verdict::Fail);
    assert!(report.starts_with("src/lib.rs:1:1: error[project-expect-placement]"));
}

#[test]
fn a_workflow_action_named_by_a_tag_fails_the_project_rules() {
    let pinned = "jobs:\n  build:\n    steps:\n      - uses: actions/checkout@11d5960a326750d5838078e36cf38b85af677262\n  release:\n    uses: ./.github/workflows/build.yml\n";
    let repository = Repository::with_rules()
        .write("old/legacy.rs", "")
        .write(".github/workflows/pinned.yml", pinned);
    assert_eq!(repository.check("rules"), (Verdict::Pass, String::new()));
    assert_eq!(repository.check("comments"), (Verdict::Pass, String::new()));
    let repository = repository.write(
        ".github/workflows/tagged.yml",
        "jobs:\n  build:\n    steps:\n      - uses: actions/checkout@v4\n",
    );
    let (verdict, report) = repository.check("rules");
    assert_eq!(verdict, Verdict::Fail);
    assert!(
        report.starts_with(".github/workflows/tagged.yml:4:"),
        "{report}"
    );
    assert!(report.contains("error[project-pinned-action]"), "{report}");
}

const LISTS: &str = r#"jobs:
  release:
    steps:
      - run: |
          echo "gh api /repos/o/r/issues?per_page=100"
          curl "https://example.com/items?per_page=100"
          gh api "/repos/${{ github.repository }}/issues?per_page=100" \
            --jq '.[].number' \
            --paginate
      - run: gh api --paginate "/repos/o/r/pulls?per_page=100"
"#;

#[test]
fn every_gh_api_command_in_a_workflow_run_is_checked_for_pagination() {
    let repository = Repository::with_rules()
        .write("old/legacy.rs", "")
        .write(".github/workflows/lists.yml", LISTS);
    assert_eq!(repository.check("rules"), (Verdict::Pass, String::new()));
    let repository = repository.write(
        ".github/workflows/pages.yml",
        "jobs:\n  release:\n    steps:\n      - run: |\n          gh api --paginate \"/repos/o/r/issues?per_page=100\"\n          ids=$(gh api \"/repos/${{ github.repository }}/pulls?per_page=100\")\n      - run: gh api \"/repos/o/r/releases?per_page=100\"\n",
    );
    let (verdict, report) = repository.check("rules");
    assert_eq!(verdict, Verdict::Fail);
    let lines: Vec<&str> = report.lines().collect();
    assert_eq!(lines.len(), 2, "{report}");
    assert!(
        lines[0].starts_with(".github/workflows/pages.yml:6:"),
        "{report}"
    );
    assert!(
        lines[1].starts_with(".github/workflows/pages.yml:7:"),
        "{report}"
    );
    assert!(
        lines
            .iter()
            .all(|line| line.contains("error[project-paginated-list]")),
        "{report}"
    );
}

const POLLS: &str = r#"jobs:
  release:
    steps:
      - run: |
          set -euo pipefail
          for number in $NUMBERS; do
            id=$(gh api "/repos/${{ github.repository }}/pulls/${number}" --jq .id)
            for _ in {1..30}; do
              sha=$(gh api "/repos/${{ github.repository }}/actions/runs/${id}" --jq .head_sha) || sha=""
              sleep 10
            done
          done
"#;

#[test]
fn an_unguarded_gh_read_in_a_polling_loop_of_a_workflow_run_fails_the_project_rules() {
    let repository = Repository::with_rules()
        .write("old/legacy.rs", "")
        .write(".github/workflows/polls.yml", POLLS);
    assert_eq!(repository.check("rules"), (Verdict::Pass, String::new()));
    let repository = repository.write(
        ".github/workflows/polls.yml",
        &POLLS.replace(" || sha=\"\"", ""),
    );
    let (verdict, report) = repository.check("rules");
    assert_eq!(verdict, Verdict::Fail);
    assert_eq!(report.lines().count(), 1, "{report}");
    assert!(
        report.starts_with(".github/workflows/polls.yml:9:"),
        "{report}"
    );
    assert!(report.contains("error[project-polling-read]"), "{report}");
}

#[test]
fn a_workflow_run_folded_or_quoted_fails_the_project_rules() {
    let repository = Repository::with_rules().write("old/legacy.rs", "").write(
        ".github/workflows/folded.yml",
        "jobs:\n  release:\n    steps:\n      - run: >-\n          gh api\n          \"/repos/o/r/issues?per_page=100\"\n",
    );
    let (verdict, report) = repository.check("rules");
    assert_eq!(verdict, Verdict::Fail);
    assert!(
        report.starts_with(".github/workflows/folded.yml:4:"),
        "{report}"
    );
    assert!(report.contains("error[project-workflow-run]"), "{report}");
}

#[test]
fn a_rule_engine_failure_is_an_error() {
    let repository = Repository::new()
        .write("lint/files.toml", CLASSES)
        .write("old/legacy.rs", "")
        .write("src/lib.rs", "");
    let (verdict, report) = repository.check("comments");
    assert_eq!(verdict, Verdict::Error);
    assert!(report.starts_with("tx-lint: ast-grep failed"));
}

const SHELL_CLASSES: &str = r#"
source = ["**/*.rs", "script/*", "tools/*"]
rejected-fixture = []
configuration = ["lint/**"]
documentation = []
asset = []
"#;

fn with_shell() -> Repository {
    let repository = Repository::with_rules().write("lint/files.toml", SHELL_CLASSES);
    repository.copy(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("shellcheckrc"),
        "lint/shellcheckrc",
    );
    repository
}

#[test]
fn a_bash_source_is_found_by_its_shebang_or_extension_and_checked_for_comments() {
    let repository = with_shell()
        .write(
            "script/setup",
            "#!/usr/bin/env bash\necho \"a # b\" \"${value#prefix}\" \"$#\"\n",
        )
        .write("tools/install.sh", "echo ready\n");
    assert_eq!(repository.check("comments"), (Verdict::Pass, String::new()));
    let repository = repository
        .write("script/setup", "#!/bin/bash\n# prose\necho ready\n")
        .write("tools/install.sh", "echo ready # trailing\n");
    let (verdict, report) = repository.check("comments");
    assert_eq!(verdict, Verdict::Fail);
    let mut lines: Vec<&str> = report.lines().collect();
    lines.sort_unstable();
    assert_eq!(lines.len(), 3, "{report}");
    for (line, location) in lines.iter().zip([
        "script/setup:1:1",
        "script/setup:2:1",
        "tools/install.sh:1:12",
    ]) {
        assert!(
            line.starts_with(&format!("{location}: error[comment-syntax-bash]")),
            "{report}"
        );
    }
}

#[test]
fn a_source_in_a_language_without_a_comment_check_fails() {
    let repository = with_shell()
        .write("tools/build", "#!/usr/bin/env python3\nprint('ready')\n")
        .write("tools/notes", "ready\n")
        .write("tools/run.py", "print('ready')\n");
    let (verdict, report) = repository.check("comments");
    assert_eq!(verdict, Verdict::Fail);
    assert_eq!(
        report,
        ["tools/build", "tools/notes", "tools/run.py"]
            .map(|path| format!("{path}: no comment check covers the language of this source file"))
            .join("\n")
    );
    assert_eq!(repository.check("rules"), (Verdict::Pass, String::new()));
}

#[test]
fn nothing_is_formatted_or_linted_without_bash_sources() {
    assert_eq!(with_shell().check("shell"), (Verdict::Pass, String::new()));
}

#[test]
fn a_formatted_and_linted_bash_source_passes() {
    let repository = with_shell().write(
        "script/setup",
        "#!/usr/bin/env bash\n\nset -euo pipefail\n\nif [[ -n ${1:-} ]]; then\n  echo \"${1}\"\nfi\n",
    );
    assert_eq!(repository.check("shell"), (Verdict::Pass, String::new()));
}

#[test]
fn an_unformatted_bash_source_fails() {
    let repository = with_shell().write(
        "script/setup",
        "#!/usr/bin/env bash\nif [[ -n ${1:-} ]]\nthen echo \"${1}\"\nfi\n",
    );
    let (verdict, report) = repository.check("shell");
    assert_eq!(verdict, Verdict::Fail);
    assert!(report.contains("--- script/setup.orig"), "{report}");
    assert!(report.contains("+++ script/setup"), "{report}");
}

#[test]
fn a_bash_source_fails_every_check_of_the_linter() {
    let repository = with_shell()
        .write("script/setup", "#!/usr/bin/env bash\necho $1\n")
        .write("tools/install.sh", "[ -n \"${1:-}\" ] && echo ready\n");
    let (verdict, report) = repository.check("shell");
    assert_eq!(verdict, Verdict::Fail);
    for expected in [
        "script/setup:2:6: note: Double quote to prevent globbing and word splitting. [SC2086]",
        "tools/install.sh:1:1: note: Prefer [[ ]] over [ ] for tests in Bash/Ksh/Busybox. [SC2292]",
    ] {
        assert!(report.contains(expected), "{expected}\n{report}");
    }
}

#[test]
fn the_rule_engines_own_suppression_does_not_hide_a_comment() {
    let directives =
        fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("suppressions.toml"))
            .expect("the suppression directives");
    let fixture = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/suppressions/ast-grep.rs"),
    )
    .expect("the rule engine's fixture");
    let repository = Repository::with_rules()
        .write("lint/suppressions.toml", &directives)
        .write("old/legacy.rs", "")
        .write("src/lib.rs", &fixture);
    assert_eq!(repository.check("comments"), (Verdict::Pass, String::new()));
    let (verdict, report) = repository.check("suppressions");
    assert_eq!(verdict, Verdict::Fail);
    assert!(report.starts_with("src/lib.rs:1: suppression directive"));
    assert!(report.ends_with("of ast-grep"));
}

#[test]
fn a_clean_source_has_no_suppressions() {
    let repository = Repository::with_rules()
        .write(
            "lint/suppressions.toml",
            "[[directive]]\ntool = \"example\"\ntoken = \"example-ignore\"\nfixture = \"example.rs\"\n",
        )
        .write("old/legacy.rs", "")
        .write("src/lib.rs", "pub fn f() {}\n");
    assert_eq!(
        repository.check("suppressions"),
        (Verdict::Pass, String::new())
    );
}

#[test]
fn every_crate_inherits_the_workspace_lint_table() {
    let repository = package(
        workspace("\"inherits\""),
        "inherits",
        "\n[lints]\nworkspace = true\n",
    );
    assert_eq!(repository.check("lints"), (Verdict::Pass, String::new()));
}

#[test]
fn a_crate_that_does_not_inherit_the_lint_table_fails() {
    let repository = package(
        package(workspace("\"silent\", \"weakened\""), "silent", ""),
        "weakened",
        "\n[lints.clippy]\nall = \"allow\"\n",
    );
    let (verdict, report) = repository.check("lints");
    assert_eq!(verdict, Verdict::Fail);
    assert!(report.contains("crate `silent` must inherit"));
    assert!(report.contains("crate `weakened` must inherit"));
}

#[test]
fn only_the_renderer_depends_on_the_ui_framework() {
    let framework = "\n[dependencies]\ngpui = { path = \"../gpui\" }\n";
    let platform = "\n[dependencies]\ngpui_platform = { path = \"../gpui_platform\" }\n";
    let repository = package(
        package(
            package(
                package(
                    workspace("\"tx-render\", \"tx-ui\", \"gpui\", \"gpui_platform\""),
                    "gpui",
                    "",
                ),
                "gpui_platform",
                "",
            ),
            "tx-render",
            framework,
        ),
        "tx-ui",
        platform,
    );
    let (verdict, report) = repository.check("boundary");
    assert_eq!(verdict, Verdict::Fail);
    assert_eq!(
        report,
        "crate `tx-ui` depends on the UI framework crate `gpui_platform`; only tx-render may"
    );
}

#[test]
fn the_boundary_holds_without_the_ui_framework() {
    let repository = package(
        workspace("\"tx-plugin\""),
        "tx-plugin",
        "\n[dependencies]\ngpuiish = { path = \"../gpuiish\" }\n",
    );
    let repository = package(repository, "gpuiish", "");
    let repository = repository.write(
        "Cargo.toml",
        "[workspace]\nresolver = \"3\"\nmembers = [\"tx-plugin\", \"gpuiish\"]\n",
    );
    assert_eq!(repository.check("boundary"), (Verdict::Pass, String::new()));
}

#[test]
fn crates_are_read_from_cargo() {
    let (verdict, report) = Repository::new().check("boundary");
    assert_eq!(verdict, Verdict::Error);
    assert!(report.starts_with("tx-lint: cargo metadata failed"));
}

const SCRIPT_CLASSES: &str = r#"
source = ["**/*.rs", "**/*.ts", "**/*.css"]
rejected-fixture = ["fixtures/**", "**/rejected/*.ts"]
configuration = ["lint/**", "**/tsconfig.json", "**/biome.json"]
documentation = []
asset = []

[[excluded]]
reason = "awaiting removal"
files = ["old/legacy.rs"]
"#;

const PROJECT: &str =
    "{\n  \"extends\": \"../lint/tsconfig.json\",\n  \"include\": [\"*.ts\"]\n}\n";
const DECLARATIONS: &str = "declare const tx: { readonly version: string };\n";

fn linter_configuration() -> String {
    let text = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("biome.jsonc"))
        .expect("the linter configuration");
    let mut configuration: Value =
        parse_to_serde_value(&text, &ParseOptions::default()).expect("the configuration parses");
    configuration
        .as_object_mut()
        .expect("the configuration is an object")
        .remove("overrides");
    serde_json::to_string_pretty(&configuration).expect("the configuration serialises")
}

fn with_scripts() -> Repository {
    let repository = Repository::new();
    let lint = Path::new(env!("CARGO_MANIFEST_DIR"));
    repository.copy(&lint.join("tsconfig.json"), "lint/tsconfig.json");
    repository
        .write("lint/biome.jsonc", &linter_configuration())
        .write("lint/files.toml", SCRIPT_CLASSES)
        .write("old/legacy.rs", "")
}

fn with_project() -> Repository {
    with_scripts()
        .write("api/tsconfig.json", PROJECT)
        .write("api/tx.d.ts", DECLARATIONS)
        .write(
            "api/index.ts",
            "export const version: string = tx.version;\n",
        )
}

#[test]
fn nothing_is_checked_without_scripts() {
    let repository = with_scripts();
    assert_eq!(
        repository.check("typescript"),
        (Verdict::Pass, String::new())
    );
    assert_eq!(repository.check("types"), (Verdict::Pass, String::new()));
}

#[test]
fn formatted_and_linted_scripts_pass() {
    assert_eq!(
        with_project().check("typescript"),
        (Verdict::Pass, String::new())
    );
}

#[test]
fn an_unformatted_or_failing_script_fails() {
    let repository = with_project().write("api/index.ts", "export var  version = tx.version\n");
    let (verdict, report) = repository.check("typescript");
    assert_eq!(verdict, Verdict::Fail);
    assert!(report.contains("api/index.ts"), "{report}");
    assert!(report.contains("format"), "{report}");
    assert!(report.contains("lint/suspicious/noVar"), "{report}");
}

#[test]
fn stylesheets_are_formatted_and_linted_with_the_scripts() {
    let repository = with_scripts().write("web/page.css", "html,\nbody {\n  margin: 0;\n}\n");
    assert_eq!(
        repository.check("typescript"),
        (Verdict::Pass, String::new())
    );
    let repository = repository.write("web/page.css", "body{margin:0;colr:red}\n");
    let (verdict, report) = repository.check("typescript");
    assert_eq!(verdict, Verdict::Fail);
    assert!(report.contains("web/page.css"), "{report}");
    assert!(report.contains("format"), "{report}");
    assert!(report.contains("noUnknownProperty"), "{report}");
}

#[test]
fn a_project_that_compiles_passes() {
    assert_eq!(
        with_project().check("types"),
        (Verdict::Pass, String::new())
    );
}

#[test]
fn a_type_error_fails() {
    let repository = with_project().write(
        "api/index.ts",
        "export const version: number = tx.version;\n",
    );
    let (verdict, report) = repository.check("types");
    assert_eq!(verdict, Verdict::Fail);
    assert!(
        report.starts_with("api/index.ts(1,14): error TS2322"),
        "{report}"
    );
}

#[test]
fn the_compiler_runs_with_the_strictness_options_beyond_strict() {
    let repository = with_project().write(
        "api/index.ts",
        "const values: readonly string[] = [];\nexport const first: string = values[0];\n",
    );
    let (verdict, report) = repository.check("types");
    assert_eq!(verdict, Verdict::Fail);
    assert!(report.contains("error TS2322"), "{report}");
}

#[test]
fn a_project_must_inherit_the_base_configuration_unchanged() {
    let repository = with_project()
        .write(
            "api/tsconfig.json",
            "{\"extends\": \"../lint/tsconfig.json\", \"compilerOptions\": {\"strict\": false}}",
        )
        .write("other/tsconfig.json", "{\"extends\": \"./base.json\"}");
    let (verdict, report) = repository.check("types");
    assert_eq!(verdict, Verdict::Fail);
    assert!(report.contains(
        "api/tsconfig.json: a TypeScript project extends lint/tsconfig.json as `../lint/tsconfig.json`, or lint/tsconfig.faces.json beside it,"
    ));
    assert!(report.contains("other/tsconfig.json: a TypeScript project extends"));
}

const PAGES: &str =
    "{\n  \"extends\": \"../lint/tsconfig.faces.json\",\n  \"include\": [\"*.ts\"]\n}\n";

fn with_pages(project: &str) -> Repository {
    let repository = with_project();
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("tsconfig.faces.json");
    repository.copy(&base, "lint/tsconfig.faces.json");
    repository
        .write(
            "plugins/web/types/react.d.ts",
            "declare module \"react\";\n",
        )
        .write("api/index.ts", "document.title = tx.version;\n")
        .write("api/tsconfig.json", project)
}

#[test]
fn a_project_may_extend_the_base_for_pages_and_no_other_uses_the_browser() {
    let repository = with_project().write("api/index.ts", "document.title = tx.version;\n");
    let (verdict, report) = repository.check("types");
    assert_eq!(verdict, Verdict::Fail);
    assert!(report.contains("api/index.ts(1,1): error TS"), "{report}");
    assert_eq!(
        with_pages(PAGES).check("types"),
        (Verdict::Pass, String::new())
    );
}

#[test]
fn a_rejected_type_fixture_of_a_project_for_pages_keeps_its_declarations() {
    let repository = with_pages(PAGES)
        .write(
            "plugins/web/types/react.d.ts",
            "declare module \"react\" {\n  export type ReactNode = string;\n}\n",
        )
        .write(
            "api/rejected/TS2322-number-as-node.ts",
            "import type { ReactNode } from \"react\";\n\nexport const node: ReactNode = 1;\n",
        );
    assert_eq!(repository.check("types"), (Verdict::Pass, String::new()));
}

#[test]
fn a_project_for_pages_sets_nothing_but_include() {
    let files = "\"files\": [\"index.ts\", \"tx.d.ts\"]";
    let plain = format!("{{\"extends\": \"../lint/tsconfig.json\", {files}}}");
    let repository = with_project().write("api/tsconfig.json", &plain);
    assert_eq!(repository.check("types"), (Verdict::Pass, String::new()));
    for set in [files, "\"compilerOptions\": {}"] {
        let project = PAGES.replacen('{', &format!("{{{set},"), 1);
        let (verdict, report) = with_pages(&project).check("types");
        assert_eq!(verdict, Verdict::Fail, "{set}");
        let refused = "api/tsconfig.json: a TypeScript project extends";
        assert!(report.contains(refused), "{set}: {report}");
    }
}

#[test]
fn a_project_configuration_must_parse() {
    let repository = with_project().write("api/tsconfig.json", "{ \"extends\": ");
    let (verdict, report) = repository.check("types");
    assert_eq!(verdict, Verdict::Error);
    assert!(report.starts_with("tx-lint: "));
}

#[test]
fn a_project_configuration_may_carry_comments_and_trailing_commas() {
    let repository = with_project().write(
        "api/tsconfig.json",
        "{\n  // The plugin API.\n  \"extends\": \"../lint/tsconfig.json\",\n  \"include\": [\"*.ts\",],\n}\n",
    );
    assert_eq!(repository.check("types"), (Verdict::Pass, String::new()));
}

#[test]
fn a_script_outside_every_project_fails() {
    let repository = with_project().write("loose/stray.ts", "export const stray = 1;\n");
    let (verdict, report) = repository.check("types");
    assert_eq!(verdict, Verdict::Fail);
    assert_eq!(
        report,
        "loose/stray.ts: not compiled by any TypeScript project extending lint/tsconfig.json or lint/tsconfig.faces.json"
    );
}

#[test]
fn a_rejected_type_fixture_passes_only_when_its_diagnostic_is_reported() {
    let repository = with_project()
        .write(
            "api/rejected/TS2540-assign-version.ts",
            "tx.version = \"1\";\n",
        )
        .write(
            "api/rejected/TS2304-unknown-name.ts",
            "export const known = tx.version;\n",
        )
        .write("api/rejected/unnamed.ts", "tx.version = \"1\";\n")
        .write("api/rejected/TSx-letters.ts", "tx.version = \"1\";\n")
        .write("api/rejected/XX2540-prefix.ts", "tx.version = \"1\";\n")
        .write("api/rejected/TS-empty.ts", "tx.version = \"1\";\n");
    let (verdict, report) = repository.check("types");
    assert_eq!(verdict, Verdict::Fail);
    let lines: Vec<&str> = report.lines().collect();
    assert_eq!(lines.len(), 5, "{report}");
    assert!(report.contains(
        "api/rejected/TS2304-unknown-name.ts: expected the compiler to report TS2304, but it reported: "
    ));
    for misnamed in [
        "TS-empty.ts",
        "TSx-letters.ts",
        "XX2540-prefix.ts",
        "unnamed.ts",
    ] {
        assert!(
            report.contains(&format!(
                "api/rejected/{misnamed}: a rejected type fixture is named `TS<code>-<name>.ts`"
            )),
            "{report}"
        );
    }
}

const EXCEPTION: &str = "{\n      \"includes\": [\"api/index.ts\"],\n      \"linter\": { \"rules\": { \"style\": { \"noDefaultExport\": \"off\" } } }\n    }";

fn with_exceptions(entries: &[&str]) -> Repository {
    let base = linter_configuration();
    let end = base.rfind('}').expect("a closing brace");
    let configuration = format!(
        "{},\n  \"overrides\": [\n    {}\n  ]\n}}\n",
        base[..end].trim_end(),
        entries.join(",\n    ")
    );
    with_project()
        .write("lint/biome.jsonc", &configuration)
        .write("api/index.ts", "export default tx.version;\n")
}

#[test]
fn an_exception_for_one_rule_in_one_file_with_a_reason_passes() {
    let repository = with_exceptions(&[&format!(
        "// The default export is the API.\n    {EXCEPTION}"
    )]);
    assert_eq!(
        repository.check("typescript"),
        (Verdict::Pass, String::new())
    );
}

#[test]
fn an_exception_without_a_reason_fails() {
    let (verdict, report) = with_exceptions(&[EXCEPTION]).check("typescript");
    assert_eq!(verdict, Verdict::Fail);
    assert_eq!(
        report,
        "lint/biome.jsonc: the exception for style/noDefaultExport in api/index.ts states no reason in a comment before it"
    );
}

#[test]
fn an_exception_that_covers_more_than_one_rule_in_one_file_fails() {
    let wider = [
        EXCEPTION.replace("[\"api/index.ts\"]", "[\"api/*.ts\"]"),
        EXCEPTION.replace("[\"api/index.ts\"]", "[\"api/index.ts\", \"api/tx.d.ts\"]"),
        EXCEPTION.replace("[\"api/index.ts\"]", "[\"api/tsconfig.json\"]"),
        EXCEPTION.replace("[\"api/index.ts\"]", "[7]"),
        EXCEPTION.replace("[\"api/index.ts\"]", "\"api/index.ts\""),
        EXCEPTION.replace("{ \"noDefaultExport\": \"off\" }", "\"off\""),
        EXCEPTION.replace("\"off\" }", "\"off\", \"noVar\": \"off\" }"),
        EXCEPTION.replace(
            "\"style\": {",
            "\"suspicious\": { \"noVar\": \"off\" }, \"style\": {",
        ),
        EXCEPTION.replace("{ \"rules\"", "{ \"enabled\": false, \"rules\""),
        EXCEPTION.replace("{ \"rules\"", "{ \"domains\""),
        EXCEPTION.replace(
            "\"linter\"",
            "\"formatter\": { \"enabled\": false },\n      \"linter\"",
        ),
        EXCEPTION.replace("\"linter\"", "\"assist\""),
        EXCEPTION.replace(
            "{ \"rules\": { \"style\": { \"noDefaultExport\": \"off\" } } }",
            "{ \"rules\": \"off\" }",
        ),
        EXCEPTION.replace(
            "{ \"rules\": { \"style\": { \"noDefaultExport\": \"off\" } } }",
            "false",
        ),
        "\"api/index.ts\"".to_owned(),
    ];
    for entry in &wider {
        let reasoned = format!("// Too wide.\n    {entry}");
        let (verdict, report) = with_exceptions(&[&reasoned]).check("typescript");
        assert_eq!(verdict, Verdict::Fail, "{entry}");
        assert_eq!(
            report,
            "lint/biome.jsonc: an exception names one source file under `includes` and one rule under `linter.rules`, and nothing else",
            "{entry}"
        );
    }
}

#[test]
fn the_linter_is_configured_once() {
    let (verdict, report) = with_project()
        .write("api/biome.json", "{ \"root\": false }\n")
        .check("typescript");
    assert_eq!(verdict, Verdict::Fail);
    assert_eq!(
        report,
        "api/biome.json: the linter is configured once, in lint/biome.jsonc"
    );
}

#[test]
fn an_unreadable_linter_configuration_is_an_error() {
    let (verdict, report) = with_project()
        .write("lint/biome.jsonc", "{ \"overrides\": [ }")
        .check("typescript");
    assert_eq!(verdict, Verdict::Error);
    assert!(report.starts_with("tx-lint: "), "{report}");
}
