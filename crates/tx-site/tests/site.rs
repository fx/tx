use std::{fs, os::unix::fs::symlink, path::Path, process::Command};

use tempfile::TempDir;
use tx_site::{
    BRANCH, COPIED, GUIDE, Heading, LLMS, LLMS_FULL, PAGE, REPOSITORY, SPECS, Spec, Summary, USAGE,
    anchor, attribute, build, confined, contained, headings, llms, page, run, specs, summary,
};

const MARKDOWN: &str = "# tx & friends\n\nAn extensible `toolbox`,\ndrawn in cells.\n\n## Install\n\nA second paragraph.\n";

const GUIDE_TEXT: &str = "# Plugins\n\nA guide.\n\n## Write a plugin\n\nText.\n\n### Modules\n\nMore.\n\n## Exit codes\n\nThe end.\n";

fn site() -> TempDir {
    let place = tempfile::tempdir().expect("a temporary directory");
    let root = place.path().join("site");
    fs::create_dir_all(&root).expect("the site directory");
    fs::write(root.join("index.md"), MARKDOWN).expect("the page source");
    for name in COPIED {
        fs::write(root.join(name), name).expect("a copied file");
    }
    let guide = place.path().join(GUIDE);
    fs::create_dir_all(guide.parent().expect("the manual")).expect("the manual directory");
    fs::write(&guide, GUIDE_TEXT).expect("the guide");
    for (name, title) in [("ui", "UI"), ("architecture", "Architecture")] {
        let spec = place.path().join(SPECS).join(name);
        fs::create_dir_all(&spec).expect("a spec directory");
        fs::write(spec.join("index.md"), format!("# {title}\n\n## Overview\n")).expect("a spec");
    }
    fs::write(place.path().join(SPECS).join("README"), "not a spec").expect("a stray file");
    place
}

fn built(place: &TempDir, out: &str) -> Result<Vec<String>, String> {
    build(
        &place.path().join("site"),
        place.path(),
        place.path(),
        Path::new(out),
    )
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
        build(
            &place.path().join("site"),
            place.path(),
            place.path(),
            out("target/site")
        ),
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
        build(
            &place.path().join("missing"),
            place.path(),
            place.path(),
            out("out")
        )
        .expect_err("no site")
        .starts_with("cannot read ")
    );
    assert!(
        build(
            &root,
            place.path(),
            &place.path().join("missing"),
            out("out")
        )
        .expect_err("no working directory")
        .starts_with("cannot resolve the working directory ")
    );
    fs::remove_file(root.join("CNAME")).expect("the domain file is removed");
    assert!(
        build(&root, place.path(), place.path(), out("fresh"))
            .expect_err("missing file")
            .starts_with("cannot copy ")
    );
    let refusal = build(&root, place.path(), place.path(), out("fresh"))
        .expect_err("a missing input with an output in place");
    assert!(
        refusal.starts_with(&format!(
            "refusing to replace fresh: cannot resolve {}: ",
            root.join("CNAME").display()
        )),
        "{refusal}"
    );
    assert!(place.path().join("fresh").join(PAGE).exists());
    fs::write(root.join("index.md"), "no heading\n").expect("the page source");
    assert!(
        build(&root, place.path(), place.path(), out("fresh"))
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
    assert!(build(&root, place.path(), place.path(), out("target/site")).is_ok());
    assert_eq!(
        listed(&previous),
        [
            "CNAME",
            "favicon.svg",
            "index.html",
            "llms-full.txt",
            "llms.txt",
            "site.css"
        ]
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
        let refusal = build(&root, place.path(), place.path(), out(linked)).expect_err("a link");
        assert!(
            refusal.starts_with(&format!("refusing to replace {linked}: "))
                && refusal.ends_with(&format!("/{at} is a symbolic link")),
            "{refusal}"
        );
    }
    assert_eq!(listed(&outside.path().join("existing")), ["kept"]);
    fs::write(place.path().join("file"), "a file").expect("a file");
    for name in ["file", "file/out"] {
        let refusal = build(&root, place.path(), place.path(), out(name)).expect_err("a file");
        assert!(refusal.ends_with("/file is not a directory"), "{refusal}");
    }
    let refusal = build(&root, place.path(), place.path(), out("site")).expect_err("the sources");
    assert_eq!(
        refusal,
        format!(
            "refusing to replace site: reading {0} passes through {0}, which is or lies inside it",
            root.display()
        )
    );
    assert!(root.join("index.md").exists());
    assert!(build(&root, place.path(), place.path(), out("target/site")).is_ok());
}

fn intact(place: &TempDir) {
    assert!(place.path().join("site/index.md").exists());
    assert!(place.path().join(GUIDE).exists());
    for name in ["ui", "architecture"] {
        assert!(
            place
                .path()
                .join(SPECS)
                .join(name)
                .join("index.md")
                .exists()
        );
    }
}

#[test]
fn a_build_refuses_to_replace_what_it_reads_from_the_repository() {
    let place = site();
    for (name, read) in [
        ("docs", GUIDE),
        ("docs/manual", GUIDE),
        ("docs/specs", SPECS),
    ] {
        let refusal = built(&place, name).expect_err("a repository input");
        assert_eq!(
            refusal,
            format!(
                "refusing to replace {name}: reading {0} passes through {0}, which is or lies inside it",
                place.path().join(read).display()
            )
        );
        intact(&place);
    }
    let parent = place.path().parent().expect("a parent directory");
    let name = place.path().file_name().expect("a name").to_string_lossy();
    let refusal = build(&place.path().join("site"), place.path(), parent, out(&name))
        .expect_err("the repository");
    assert_eq!(
        refusal,
        format!(
            "refusing to replace {name}: reading {0} passes through {0}, which is or lies inside it",
            place.path().display()
        )
    );
    intact(&place);
    assert!(built(&place, "target/site").is_ok());
    intact(&place);
}

fn moved(place: &TempDir, from: &str, to: &Path) {
    let at = place.path().join(from);
    fs::create_dir_all(to.parent().expect("a parent")).expect("the destination's parent");
    fs::rename(&at, to).expect("the input is moved");
    symlink(to, &at).expect("a link to the moved input");
}

fn refused(place: &TempDir, name: &str, input: &Path, through: &Path) {
    assert_eq!(
        built(place, name).expect_err("an input read through the output"),
        format!(
            "refusing to replace {name}: reading {} passes through {}, which is or lies inside it",
            input.display(),
            through.display()
        )
    );
}

#[test]
fn a_build_refuses_to_replace_a_link_inside_it_that_an_input_is_read_through() {
    let place = site();
    let guide = place.path().join(GUIDE);
    let elsewhere = place.path().join("elsewhere");
    moved(&place, GUIDE, &elsewhere.join("plugins.md"));
    refused(&place, "docs/manual", &guide, &guide);
    assert_eq!(
        fs::read_link(&guide).expect("the link is kept"),
        elsewhere.join("plugins.md")
    );
    assert!(elsewhere.join("plugins.md").exists());
    let specs = place.path().join(SPECS);
    moved(&place, "docs/manual", &elsewhere.join("manual"));
    moved(&place, SPECS, &elsewhere.join("specs"));
    refused(&place, "docs", &guide, &guide);
    assert!(fs::read_link(place.path().join("docs/manual")).is_ok());
    assert!(fs::read_link(&specs).is_ok());
    intact(&place);
    assert!(built(&place, "target/site").is_ok());
    intact(&place);
}

#[test]
fn a_build_refuses_to_replace_a_link_in_a_chain_an_input_is_read_through() {
    let place = site();
    let output = place.path().join("target/site");
    fs::create_dir_all(&output).expect("an output directory");
    let guide = place.path().join(GUIDE);
    fs::rename(&guide, place.path().join("plugins.md")).expect("the guide is moved");
    symlink("../../plugins.md", output.join("chained")).expect("a link out of the output");
    symlink(output.join("chained"), &guide).expect("a link into the output");
    refused(&place, "target/site", &guide, &output);
    assert!(fs::read_link(output.join("chained")).is_ok());
    intact(&place);
    fs::remove_file(&guide).expect("the link is removed");
    fs::rename(place.path().join("plugins.md"), &guide).expect("the guide is restored");
    let cname = place.path().join("site/CNAME");
    fs::remove_file(&cname).expect("the domain file is replaced");
    symlink(place.path().join("loop"), &cname).expect("a link into a loop");
    symlink("loop", place.path().join("loop")).expect("a looping link");
    let refusal = built(&place, "target/site").expect_err("a looping input");
    assert_eq!(
        refusal,
        format!(
            "refusing to replace target/site: cannot resolve {}: too many symbolic links",
            cname.display()
        )
    );
    assert!(fs::read_link(output.join("chained")).is_ok());
}

#[test]
fn a_build_refuses_to_replace_a_file_an_input_links_to() {
    let place = site();
    let output = place.path().join("target/site");
    fs::create_dir_all(&output).expect("an output directory");
    let held = output.join("held");
    for read in [
        "site/index.md".to_owned(),
        "site/CNAME".to_owned(),
        "site/site.css".to_owned(),
        GUIDE.to_owned(),
        format!("{SPECS}/ui/index.md"),
    ] {
        let input = place.path().join(&read);
        let kept = fs::read(&input).expect("the input");
        fs::write(&held, &kept).expect("the linked file");
        fs::remove_file(&input).expect("the input is replaced");
        symlink(&held, &input).expect("a link into the output");
        let refusal = built(&place, "target/site").expect_err("a linked input");
        assert_eq!(
            refusal,
            format!(
                "refusing to replace target/site: reading {} passes through {}, which is or lies inside it",
                input.display(),
                output.display()
            )
        );
        assert_eq!(fs::read(&held).expect("the linked file is kept"), kept);
        fs::remove_file(&input).expect("the link is removed");
        fs::write(&input, &kept).expect("the input is restored");
    }
    intact(&place);
    assert!(built(&place, "target/site").is_ok());
    intact(&place);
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
    let (code, lines) = run(&arguments(&["site", ".", "../out"]), place.path());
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
    assert_eq!(run(&arguments(&["site", "out"]), place.path()).0, 2);
    assert_eq!(run(&arguments(&["site", ".", "out"]), place.path()).0, 0);
    let (code, lines) = run(&arguments(&["missing", ".", "out"]), place.path());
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
    let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let place = tempfile::tempdir().expect("a temporary directory");
    assert!(
        build(
            &repository.join("site"),
            &repository,
            place.path(),
            out("site")
        )
        .is_ok()
    );
    let index = fs::read_to_string(repository.join("site/index.md")).expect("the page source");
    assert!(
        index.contains(&format!("]({REPOSITORY}#readme)")),
        "{index}"
    );
    assert!(
        index.contains(&format!("]({REPOSITORY}/blob/{BRANCH}/{GUIDE})")),
        "{index}"
    );
    assert_eq!(
        fs::read_to_string(place.path().join("site").join(LLMS_FULL)).expect("llms-full.txt"),
        fs::read_to_string(repository.join(GUIDE)).expect("the guide")
    );
}

fn read(place: &TempDir, out: &str, name: &str) -> String {
    fs::read_to_string(place.path().join(out).join(name)).expect("a built file")
}

#[test]
fn llms_txt_opens_with_the_site_title_and_description() {
    let place = site();
    assert!(built(&place, "out").is_ok());
    let index = read(&place, "out", LLMS);
    assert!(
        index.starts_with(
            "# tx & friends\n\n> An extensible toolbox, drawn in cells.\n\n## Plugins\n\n"
        ),
        "{index}"
    );
    fs::write(
        place.path().join("site/index.md"),
        "# Another title\n\nAnother description.\n",
    )
    .expect("the page source");
    assert!(built(&place, "out").is_ok());
    assert!(
        read(&place, "out", LLMS).starts_with("# Another title\n\n> Another description.\n\n"),
        "the heading and summary follow the site"
    );
}

#[test]
fn llms_txt_links_the_guide_its_sections_the_full_text_and_each_spec() {
    let place = site();
    assert!(built(&place, "out").is_ok());
    assert_eq!(
        read(&place, "out", LLMS),
        format!(
            "# tx & friends\n\n> An extensible toolbox, drawn in cells.\n\n## Plugins\n\n\
             - [Plugins]({REPOSITORY}/raw/main/docs/manual/plugins.md)\n\
             - [Write a plugin]({REPOSITORY}/blob/main/docs/manual/plugins.md#write-a-plugin)\n\
             - [Exit codes]({REPOSITORY}/blob/main/docs/manual/plugins.md#exit-codes)\n\
             - [llms-full.txt](llms-full.txt)\n\n## Specs\n\n\
             - [Architecture]({REPOSITORY}/raw/main/docs/specs/architecture/index.md)\n\
             - [UI]({REPOSITORY}/raw/main/docs/specs/ui/index.md)\n"
        )
    );
}

#[test]
fn a_section_added_to_the_guide_appears_in_llms_txt() {
    let place = site();
    assert!(built(&place, "out").is_ok());
    assert!(!read(&place, "out", LLMS).contains("Develop a plugin"));
    let guide = format!("{GUIDE_TEXT}\n## Develop a plugin\n\nRun it.\n");
    fs::write(place.path().join(GUIDE), &guide).expect("the edited guide");
    assert!(built(&place, "out").is_ok());
    assert!(read(&place, "out", LLMS).contains(&format!(
        "- [Develop a plugin]({REPOSITORY}/blob/main/docs/manual/plugins.md#develop-a-plugin)\n"
    )));
    assert_eq!(read(&place, "out", LLMS_FULL), guide);
}

#[test]
fn llms_full_txt_is_the_guide() {
    let place = site();
    assert!(built(&place, "out").is_ok());
    assert_eq!(read(&place, "out", LLMS_FULL), GUIDE_TEXT);
}

#[test]
fn anchors_are_the_ones_the_rendered_guide_gives_its_headings() {
    assert_eq!(
        anchor("Drive tx without a window"),
        "drive-tx-without-a-window"
    );
    assert_eq!(anchor("Migrating from tx 2"), "migrating-from-tx-2");
    assert_eq!(
        anchor("Stop, or don't: A_B \u{2014} C"),
        "stop-or-dont-a_b--c"
    );
    assert_eq!(
        headings(
            "# Top\n\n## The `plugins` capability\n\n### Top\n\n#### Top\n\n##### Five\n\n###### Six\n"
        ),
        [
            Heading {
                level: 1,
                text: "Top".to_owned(),
                anchor: "top".to_owned()
            },
            Heading {
                level: 2,
                text: "The plugins capability".to_owned(),
                anchor: "the-plugins-capability".to_owned()
            },
            Heading {
                level: 3,
                text: "Top".to_owned(),
                anchor: "top-1".to_owned()
            },
            Heading {
                level: 4,
                text: "Top".to_owned(),
                anchor: "top-2".to_owned()
            },
            Heading {
                level: 5,
                text: "Five".to_owned(),
                anchor: "five".to_owned()
            },
            Heading {
                level: 6,
                text: "Six".to_owned(),
                anchor: "six".to_owned()
            },
        ]
    );
}

#[test]
fn a_guide_without_a_title_and_no_specs_still_link_the_guide() {
    let summary = Summary {
        title: "tx".to_owned(),
        description: "A toolbox.".to_owned(),
    };
    assert_eq!(
        llms(&summary, "## Only\n", &[]),
        format!(
            "# tx\n\n> A toolbox.\n\n## {GUIDE}\n\n\
             - [{GUIDE}]({REPOSITORY}/raw/main/{GUIDE})\n\
             - [Only]({REPOSITORY}/blob/main/{GUIDE}#only)\n\
             - [llms-full.txt](llms-full.txt)\n"
        )
    );
    let spec = Spec {
        path: "docs/specs/ui/index.md".to_owned(),
        title: "UI".to_owned(),
    };
    assert!(llms(&summary, "", &[spec]).ends_with(&format!(
        "## Specs\n\n- [UI]({REPOSITORY}/raw/main/docs/specs/ui/index.md)\n"
    )));
}

#[test]
fn the_specs_are_listed_by_directory_with_their_titles() {
    let place = site();
    assert_eq!(
        specs(place.path()),
        Ok(vec![
            Spec {
                path: "docs/specs/architecture/index.md".to_owned(),
                title: "Architecture".to_owned()
            },
            Spec {
                path: "docs/specs/ui/index.md".to_owned(),
                title: "UI".to_owned()
            },
        ])
    );
    fs::write(place.path().join(SPECS).join("ui/index.md"), "No title.\n").expect("a spec");
    let untitled = specs(place.path()).expect_err("an untitled spec");
    assert!(
        untitled.ends_with("/docs/specs/ui/index.md must have a level-one heading, its title"),
        "{untitled}"
    );
    assert!(
        built(&place, "out")
            .expect_err("an untitled spec")
            .ends_with("its title")
    );
    fs::write(place.path().join(SPECS).join("ui/index.md"), "#\n").expect("a spec");
    assert!(specs(place.path()).is_err());
    let dangling = place.path().join(SPECS).join("gone");
    symlink(place.path().join("nowhere"), &dangling).expect("a dangling link");
    let unreadable = specs(place.path()).expect_err("an entry that cannot be read");
    assert!(
        unreadable.starts_with(&format!("cannot read {}: ", dangling.display())),
        "{unreadable}"
    );
    assert!(
        built(&place, "out")
            .expect_err("an entry that cannot be read")
            .starts_with("cannot read ")
    );
    fs::remove_file(&dangling).expect("the link is removed");
    fs::remove_file(place.path().join(SPECS).join("ui/index.md")).expect("the spec is removed");
    assert!(
        specs(place.path())
            .expect_err("a missing spec")
            .starts_with("cannot read ")
    );
    fs::remove_dir_all(place.path().join(SPECS)).expect("the specs are removed");
    assert!(
        specs(place.path())
            .expect_err("no specs")
            .starts_with("cannot read ")
    );
}

#[test]
fn a_build_without_the_guide_fails_before_replacing_anything() {
    let place = site();
    assert!(built(&place, "out").is_ok());
    fs::remove_file(place.path().join(GUIDE)).expect("the guide is removed");
    assert!(
        built(&place, "out")
            .expect_err("no guide")
            .starts_with("cannot read ")
    );
    assert_eq!(read(&place, "out", LLMS_FULL), GUIDE_TEXT);
}
