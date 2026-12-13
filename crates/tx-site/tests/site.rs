use std::{fs, os::unix::fs::symlink, path::Path, process::Command};

use tempfile::TempDir;
use tx_site::{
    COPIED, PAGE, Summary, USAGE, attribute, build, confined, contained, page, run, summary,
};

const MARKDOWN: &str = "# tx & friends\n\nAn extensible `toolbox`,\ndrawn in cells.\n\n## Install\n\nA second paragraph.\n";

fn site() -> TempDir {
    let place = tempfile::tempdir().expect("a temporary directory");
    let root = place.path().join("site");
    fs::create_dir_all(&root).expect("the site directory");
    fs::write(root.join("index.md"), MARKDOWN).expect("the page source");
    for name in COPIED {
        fs::write(root.join(name), name).expect("a copied file");
    }
    place
}

fn arguments(values: &[&str]) -> Vec<String> {
    values.iter().map(|&value| value.to_owned()).collect()
}

#[test]
fn the_title_and_description_come_from_the_opening_heading_and_paragraph() {
    assert_eq!(
        summary(MARKDOWN),
        Ok(Summary {
            title: "tx & friends".to_owned(),
            description: "An extensible toolbox, drawn in cells.".to_owned(),
        })
    );
    let refused = Err("index.md must open with a level-one heading and a paragraph, which become the page title and description".to_owned());
    assert_eq!(summary("# Title only\n"), refused);
    assert_eq!(summary(""), refused);
    assert_eq!(summary("#\n\nText.\n"), refused);
}

#[test]
fn nothing_may_come_before_the_title() {
    let refused = Err("index.md must open with its level-one heading, which becomes the page title, with nothing before it".to_owned());
    assert_eq!(summary("A paragraph.\n\n# Title\n\nText.\n"), refused);
    assert_eq!(summary("## Not a title\n\n# Title\n\nText.\n"), refused);
    assert_eq!(summary("---\n\n# Title\n\nText.\n"), refused);
}

#[test]
fn the_description_follows_the_title_directly() {
    let refused = Err("index.md must follow its level-one heading directly with the paragraph that becomes the page description".to_owned());
    assert_eq!(summary("# Title\n\n## Section\n\nText.\n"), refused);
    assert_eq!(summary("# Title\n\n- item\n\nText.\n"), refused);
    assert_eq!(summary("# Title\n\n```\ncode\n```\n\nText.\n"), refused);
    assert_eq!(
        summary("# *tx*\n\nText.\n\n# Second\n\nMore.\n"),
        Ok(Summary {
            title: "tx".to_owned(),
            description: "Text.".to_owned(),
        })
    );
}

#[test]
fn attributes_are_escaped() {
    assert_eq!(
        attribute(r#"a & b < c > d "e" 'f'"#),
        "a &amp; b &lt; c &gt; d &quot;e&quot; &#39;f&#39;"
    );
}

#[test]
fn the_page_wraps_the_rendered_markdown() {
    let rendered = page(MARKDOWN).expect("a page");
    assert!(rendered.starts_with("<!doctype html>\n"), "{rendered}");
    assert!(
        rendered.contains("<title>tx &amp; friends</title>"),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "<meta name=\"description\" content=\"An extensible toolbox, drawn in cells.\">"
        ),
        "{rendered}"
    );
    assert!(rendered.contains("<h1>tx &amp; friends</h1>"), "{rendered}");
    assert!(rendered.contains("<code>toolbox</code>"), "{rendered}");
    assert!(rendered.contains("<h2>Install</h2>"), "{rendered}");
    assert!(rendered.contains("href=\"site.css\""), "{rendered}");
    assert!(
        rendered.ends_with("</main>\n</body>\n</html>\n"),
        "{rendered}"
    );
    assert!(page("no heading").is_err());
}

fn out(name: &str) -> &Path {
    Path::new(name)
}

fn listed(directory: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(directory)
        .expect("the directory")
        .map(|entry| {
            entry
                .expect("an entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort_unstable();
    names
}

#[test]
fn the_site_is_built_with_its_static_files() {
    let place = site();
    let built = fs::canonicalize(place.path())
        .expect("the place")
        .join("target/site");
    assert_eq!(
        build(&place.path().join("site"), place.path(), out("target/site")),
        Ok(vec![format!("built the site in {}", built.display())])
    );
    assert_eq!(
        fs::read_to_string(built.join(PAGE)).expect("the page"),
        page(MARKDOWN).expect("a page")
    );
    for name in COPIED {
        assert_eq!(
            fs::read_to_string(built.join(name)).expect("a copied file"),
            name
        );
    }
}

#[test]
fn a_build_that_cannot_complete_fails() {
    let place = site();
    let root = place.path().join("site");
    assert!(
        build(&place.path().join("missing"), place.path(), out("out"))
            .expect_err("no site")
            .starts_with("cannot read ")
    );
    assert!(
        build(&root, &place.path().join("missing"), out("out"))
            .expect_err("no working directory")
            .starts_with("cannot resolve the working directory ")
    );
    fs::remove_file(root.join("CNAME")).expect("the domain file is removed");
    assert!(
        build(&root, place.path(), out("fresh"))
            .expect_err("missing file")
            .starts_with("cannot copy ")
    );
    fs::write(root.join("index.md"), "no heading\n").expect("the page source");
    assert!(
        build(&root, place.path(), out("fresh"))
            .expect_err("no title")
            .starts_with("index.md must open")
    );
}

#[test]
fn every_build_replaces_the_previous_one() {
    let place = site();
    let root = place.path().join("site");
    let previous = place.path().join("target/site");
    fs::create_dir_all(previous.join("old")).expect("an earlier build");
    fs::write(previous.join("stale.html"), "stale").expect("a stale file");
    fs::write(previous.join("old/page.html"), "stale").expect("a stale nested file");
    assert!(build(&root, place.path(), out("target/site")).is_ok());
    assert_eq!(
        listed(&previous),
        ["CNAME", "favicon.svg", "index.html", "site.css"]
    );
}

#[test]
fn a_build_replaces_only_a_plain_output_directory_inside_the_working_directory() {
    let place = site();
    let root = place.path().join("site");
    let outside = tempfile::tempdir().expect("a directory outside");
    fs::create_dir_all(outside.path().join("existing")).expect("a directory to keep");
    fs::write(outside.path().join("existing/kept"), "kept").expect("a file to keep");
    symlink(outside.path(), place.path().join("link")).expect("a linked ancestor");
    fs::create_dir_all(place.path().join("target/deep")).expect("a deeper directory");
    symlink(outside.path(), place.path().join("target/deep/link")).expect("a deeper link");
    symlink(outside.path().join("existing"), place.path().join("final")).expect("a final link");
    for (linked, at) in [
        ("link/existing", "link"),
        ("target/deep/link/existing", "target/deep/link"),
        ("final", "final"),
    ] {
        let refusal = build(&root, place.path(), out(linked)).expect_err("a link");
        assert!(
            refusal.starts_with(&format!("refusing to replace {linked}: "))
                && refusal.ends_with(&format!("/{at} is a symbolic link")),
            "{refusal}"
        );
    }
    assert_eq!(listed(&outside.path().join("existing")), ["kept"]);
    fs::write(place.path().join("file"), "a file").expect("a file");
    for name in ["file", "file/out"] {
        let refusal = build(&root, place.path(), out(name)).expect_err("a file");
        assert!(refusal.ends_with("/file is not a directory"), "{refusal}");
    }
    let refusal = build(&root, place.path(), out("site")).expect_err("the sources");
    assert_eq!(
        refusal,
        "refusing to replace site: it holds the site sources"
    );
    assert!(root.join("index.md").exists());
    assert!(build(&root, place.path(), out("target/site")).is_ok());
}

#[test]
fn the_output_directory_stays_below_the_working_directory() {
    assert!(contained(out("target/site")));
    assert!(contained(out("out")));
    for refused in [
        "",
        ".",
        "./out",
        "..",
        "../out",
        "target/../site",
        "/tmp/site",
    ] {
        assert!(!contained(out(refused)), "{refused}");
    }
    let place = site();
    assert_eq!(
        confined(place.path(), out("target/site")),
        Ok(fs::canonicalize(place.path())
            .expect("the place")
            .join("target/site"))
    );
    let (code, lines) = run(&arguments(&["site", "../out"]), place.path());
    assert_eq!(code, 1);
    assert!(
        lines[0].starts_with("tx-site: the output directory ../out must be a relative path"),
        "{lines:?}"
    );
}

#[test]
fn the_tool_reports_through_its_exit_code() {
    let place = site();
    assert_eq!(run(&[], place.path()), (2, vec![USAGE.to_owned()]));
    assert_eq!(run(&arguments(&["site", "out"]), place.path()).0, 0);
    let (code, lines) = run(&arguments(&["missing", "out"]), place.path());
    assert_eq!(code, 1);
    assert!(lines[0].starts_with("tx-site: cannot read "), "{lines:?}");
}

#[test]
fn the_binary_runs_the_tool() {
    let output = Command::new(env!("CARGO_BIN_EXE_tx-site"))
        .output()
        .expect("the binary runs");
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!("{USAGE}\n")
    );
}

#[test]
fn the_repository_site_builds() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../site");
    let place = tempfile::tempdir().expect("a temporary directory");
    assert!(build(&root, place.path(), out("site")).is_ok());
}
