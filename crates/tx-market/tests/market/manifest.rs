use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::PathBuf,
};

use tx_market::manifest::{
    Capabilities, Declaration, MANIFEST, MEMORY_CEILING, MEMORY_DEFAULT, Manifest, ManifestError,
    Module, Origins, RESPONSE_CEILING, RESPONSE_DEFAULT, Use,
};

use crate::support::{Sandbox, manifest, plugin};

fn content_error(text: &str) -> String {
    match Manifest::parse(text.as_bytes()) {
        Err(ManifestError::Content(message)) => message,
        other => panic!("expected a content error for {text}, got {other:?}"),
    }
}

fn with_plugin(fields: &str) -> String {
    manifest(&format!(
        r#"{{"name": "notes", "entry": "notes/index.ts"{fields}}}"#
    ))
}

#[test]
fn a_manifest_names_its_plugins_in_order() {
    let parsed = Manifest::parse(
        manifest(&format!(
            r#"{},{{"name": "b", "entry": "./b/../c/index.ts", "description": "Bee", "home": true}}"#,
            plugin("a", "a/index.ts")
        ))
        .as_bytes(),
    )
    .expect("a valid manifest");
    let names: Vec<_> = parsed
        .plugins
        .iter()
        .map(|plugin| plugin.name.as_str())
        .collect();
    assert_eq!(names, ["a", "b"]);
    assert_eq!(parsed.plugins[1].description.as_deref(), Some("Bee"));
    assert!(parsed.plugins[1].home);
    assert_eq!(
        parsed.plugins[1].entry_directory(),
        Some(PathBuf::from("c"))
    );
    assert!(parsed.plugins[0].provides.is_none() && parsed.plugins[0].uses.is_empty());
    assert!(parsed.version.is_none() && parsed.tx.is_none());
}

#[test]
fn the_document_must_be_a_json_object_with_plugins() {
    assert!(content_error("not json").starts_with("not valid JSON"));
    assert_eq!(content_error("[]"), "must be a JSON object");
    assert_eq!(content_error("{}"), "plugins: must be a non-empty array");
    assert_eq!(
        content_error(r#"{"plugins": []}"#),
        "plugins: must be a non-empty array"
    );
    assert_eq!(
        content_error(&manifest("1")),
        "plugins[0]: must be an object"
    );
}

#[test]
fn plugin_names_are_checked() {
    assert_eq!(
        content_error(&manifest(r#"{"entry": "a.ts"}"#)),
        "plugins[0].name: must be a plugin name"
    );
    assert!(
        content_error(&manifest(&plugin("-dash", "a.ts")))
            .starts_with("plugins[0].name: \"-dash\" must begin")
    );
    assert!(content_error(&manifest(&plugin("marketplace", "a.ts"))).contains("reserved"));
    assert!(content_error(&manifest(&plugin("update", "a.ts"))).contains("reserved"));
    assert!(content_error(&manifest(&plugin("drive", "a.ts"))).contains("reserved"));
    assert_eq!(
        content_error(&manifest(&format!(
            "{},{}",
            plugin("a", "a.ts"),
            plugin("a", "b.ts")
        ))),
        "plugins[1].name: \"a\" is already declared by plugins[0]"
    );
}

#[test]
fn an_entry_must_stay_inside_the_marketplace() {
    for entry in [
        "",
        "/etc/passwd",
        "../outside.ts",
        "a/../../outside.ts",
        "a\\u0000b",
    ] {
        assert_eq!(
            content_error(&manifest(&plugin("a", entry))),
            "plugins[0].entry: must be a non-empty relative path inside the marketplace",
            "{entry}"
        );
    }
}

#[test]
fn a_package_member_is_refused_as_an_earlier_major_version() {
    let message = content_error(&with_plugin(r#", "package": "notes""#));
    assert!(
        message.starts_with("plugins[0] (notes): targets an earlier major version of tx"),
        "{message}"
    );
    let unnamed = content_error(&manifest(r#"{"package": "x"}"#));
    assert!(
        unnamed.starts_with("plugins[0]: targets an earlier major version"),
        "{unnamed}"
    );
}

#[test]
fn optional_plugin_members_are_typed() {
    assert_eq!(
        content_error(&with_plugin(r#", "description": 1"#)),
        "plugins[0].description: must be a string"
    );
    assert_eq!(
        content_error(&with_plugin(r#", "home": "yes""#)),
        "plugins[0].home: must be a boolean"
    );
}

#[test]
fn fetch_is_true_for_any_origin_and_nothing_else_stands_for_it() {
    let parsed = Manifest::parse(with_plugin(r#", "capabilities": {"fetch": true}"#).as_bytes())
        .expect("fetch may be true");
    let fetch = &parsed.plugins[0].capabilities.fetch;
    assert_eq!(fetch, &Origins::Any);
    assert!(!fetch.is_empty());
    assert!(fetch.contains("http://localhost:8080"));
    assert!(Origins::default().is_empty());
    assert!(!Origins::default().contains("https://api.example.com"));
    let refused = [
        (
            r#"{"fetch": false}"#,
            "plugins[0].capabilities.fetch: must be true or a non-empty array of http or https origins with nothing after the host and port",
        ),
        (
            r#"{"fetch": "*"}"#,
            "plugins[0].capabilities.fetch: must be true or a non-empty array of http or https origins with nothing after the host and port",
        ),
        (
            r#"{"fetch": {}}"#,
            "plugins[0].capabilities.fetch: must be true or a non-empty array of http or https origins with nothing after the host and port",
        ),
        (
            r#"{"fetch": ["*"]}"#,
            "plugins[0].capabilities.fetch[0]: must be http or https origins with nothing after the host and port",
        ),
        (
            r#"{"fetch": [true]}"#,
            "plugins[0].capabilities.fetch[0]: must be http or https origins with nothing after the host and port",
        ),
    ];
    for (capabilities, expected) in refused {
        assert_eq!(
            content_error(&with_plugin(&format!(
                r#", "capabilities": {capabilities}"#
            ))),
            expected
        );
    }
}

#[test]
fn listen_is_addresses_and_ports_or_true_and_nothing_else() {
    let declared = |capabilities: &str| {
        let text = with_plugin(&format!(r#", "capabilities": {capabilities}"#));
        let parsed = Manifest::parse(text.as_bytes()).expect("a valid listen");
        parsed.plugins[0].capabilities.listen.clone()
    };
    assert_eq!(declared(r#"{"listen": true}"#), Origins::Any);
    for address in [
        "0.0.0.0:1",
        "192.0.2.7:65535",
        "[::]:8080",
        "[2001:db8::1]:80",
    ] {
        assert_eq!(
            declared(&format!(r#"{{"listen": ["{address}"]}}"#)),
            Origins::Listed(vec![address.to_owned()])
        );
    }
    let each = "addresses, each an IP address and a port from 1 to 65535";
    let list =
        format!("plugins[0].capabilities.listen: must be true or a non-empty array of {each}");
    for whole in ["false", "[]", "{}", "8080", "\"127.0.0.1:8080\""] {
        let text = with_plugin(&format!(r#", "capabilities": {{"listen": {whole}}}"#));
        assert_eq!(content_error(&text), list, "{whole}");
    }
    let one = format!("plugins[0].capabilities.listen[1]: must be {each}");
    for address in [
        "\"localhost:8080\"",
        "\"127.0.0.1\"",
        "\"127.0.0.1:0\"",
        "\"127.0.0.1:65536\"",
        "\"127.0.0.1:http\"",
        "\"::1:8080\"",
        "\"[::1]\"",
        "\"[fe80::1%1]:8080\"",
        "\"http://127.0.0.1:8080\"",
        "\"*:8080\"",
        "\"\"",
        "true",
    ] {
        let capabilities = format!(r#"{{"listen": ["127.0.0.1:8080", {address}]}}"#);
        let text = with_plugin(&format!(r#", "capabilities": {capabilities}"#));
        assert_eq!(content_error(&text), one, "{address}");
    }
}

#[test]
fn images_are_https_origins_or_true_and_nothing_else() {
    let parsed = Manifest::parse(with_plugin(r#", "capabilities": {"images": true}"#).as_bytes())
        .expect("images may be true");
    assert_eq!(parsed.plugins[0].capabilities.images, Origins::Any);
    assert_eq!(parsed.plugins[0].capabilities.fetch, Origins::default());
    let list =
        "must be true or a non-empty array of https origins with nothing after the host and port";
    let origin = "must be https origins with nothing after the host and port";
    let refused = [
        (
            r#"{"images": false}"#,
            format!("plugins[0].capabilities.images: {list}"),
        ),
        (
            r#"{"images": []}"#,
            format!("plugins[0].capabilities.images: {list}"),
        ),
        (
            r#"{"images": "https://img.example.com"}"#,
            format!("plugins[0].capabilities.images: {list}"),
        ),
        (
            r#"{"images": ["http://img.example.com"]}"#,
            format!("plugins[0].capabilities.images[0]: {origin}"),
        ),
        (
            r#"{"images": ["https://img.example.com", "http://localhost"]}"#,
            format!("plugins[0].capabilities.images[1]: {origin}"),
        ),
        (
            r#"{"images": ["https://img.example.com/"]}"#,
            format!("plugins[0].capabilities.images[0]: {origin}"),
        ),
        (
            r#"{"images": ["https://user@img.example.com"]}"#,
            format!("plugins[0].capabilities.images[0]: {origin}"),
        ),
        (
            r#"{"images": ["https:"]}"#,
            format!("plugins[0].capabilities.images[0]: {origin}"),
        ),
        (
            r#"{"images": ["*"]}"#,
            format!("plugins[0].capabilities.images[0]: {origin}"),
        ),
        (
            r#"{"images": [true]}"#,
            format!("plugins[0].capabilities.images[0]: {origin}"),
        ),
    ];
    for (capabilities, expected) in refused {
        assert_eq!(
            content_error(&with_plugin(&format!(
                r#", "capabilities": {capabilities}"#
            ))),
            expected
        );
    }
}

#[test]
fn audio_is_declared_as_true() {
    for declared in ["false", "1", "\"yes\""] {
        assert_eq!(
            content_error(&with_plugin(&format!(
                r#", "capabilities": {{"audio": {declared}}}"#
            ))),
            "plugins[0].capabilities.audio: must be true"
        );
    }
}

fn among<const N: usize>(texts: [&str; N]) -> Origins {
    Origins::Listed(texts.map(str::to_owned).to_vec())
}

#[test]
fn capabilities_are_validated_for_shape() {
    let parsed = Manifest::parse(
        with_plugin(
            r#", "capabilities": {"clipboard": true, "browse": true, "storage": true, "plugins": true, "marketplaces": true, "fetch": ["https://api.example.com", "http://[::1]:8080", "http://localhost"], "listen": ["127.0.0.1:8080", "[::1]:8080"], "images": ["https://img.example.com", "https://[::1]:8443"], "exec": ["git"], "audio": true, "memory": 256, "response": 16}"#,
        )
        .as_bytes(),
    )
    .expect("valid capabilities");
    assert_eq!(
        parsed.plugins[0].capabilities,
        Capabilities {
            clipboard: true,
            browse: true,
            storage: true,
            fetch: among([
                "https://api.example.com",
                "http://[::1]:8080",
                "http://localhost"
            ]),
            listen: among(["127.0.0.1:8080", "[::1]:8080"]),
            images: among(["https://img.example.com", "https://[::1]:8443"]),
            exec: vec!["git".to_owned()],
            audio: true,
            plugins: true,
            marketplaces: true,
            memory: Some(256),
            response: Some(16),
        }
    );
    let cases = [
        (r#""yes""#, "plugins[0].capabilities: must be an object"),
        (
            r#"{"clipboard": false}"#,
            "plugins[0].capabilities.clipboard: must be true",
        ),
        (
            r#"{"storage": 1}"#,
            "plugins[0].capabilities.storage: must be true",
        ),
        (
            r#"{"plugins": null}"#,
            "plugins[0].capabilities.plugins: must be true",
        ),
        (
            r#"{"network": true}"#,
            "plugins[0].capabilities.network: is not a capability this tx knows",
        ),
        (
            r#"{"fetch": []}"#,
            "plugins[0].capabilities.fetch: must be true or a non-empty array of http or https origins with nothing after the host and port",
        ),
        (
            r#"{"fetch": "https://a.example"}"#,
            "plugins[0].capabilities.fetch: must be true or a non-empty array of http or https origins with nothing after the host and port",
        ),
        (
            r#"{"exec": true}"#,
            "plugins[0].capabilities.exec: must be a non-empty array of program names without a path separator",
        ),
        (
            r#"{"fetch": ["https://a.example/"]}"#,
            "plugins[0].capabilities.fetch[0]: must be http or https origins with nothing after the host and port",
        ),
        (
            r#"{"fetch": ["ftp://a.example"]}"#,
            "plugins[0].capabilities.fetch[0]: must be http or https origins with nothing after the host and port",
        ),
        (
            r#"{"fetch": ["https://a.example:0"]}"#,
            "plugins[0].capabilities.fetch[0]: must be http or https origins with nothing after the host and port",
        ),
        (
            r#"{"fetch": ["https://a.example:70000"]}"#,
            "plugins[0].capabilities.fetch[0]: must be http or https origins with nothing after the host and port",
        ),
        (
            r#"{"fetch": ["https://user@a.example"]}"#,
            "plugins[0].capabilities.fetch[0]: must be http or https origins with nothing after the host and port",
        ),
        (
            r#"{"fetch": [1]}"#,
            "plugins[0].capabilities.fetch[0]: must be http or https origins with nothing after the host and port",
        ),
        (
            r#"{"exec": ["/usr/bin/git"]}"#,
            "plugins[0].capabilities.exec[0]: must be program names without a path separator",
        ),
        (
            r#"{"exec": [""]}"#,
            "plugins[0].capabilities.exec[0]: must be program names without a path separator",
        ),
    ];
    for (capabilities, expected) in cases {
        assert_eq!(
            content_error(&with_plugin(&format!(
                r#", "capabilities": {capabilities}"#
            ))),
            expected
        );
    }
}

fn bounds(declared: &str) -> Capabilities {
    Manifest::parse(with_plugin(&format!(r#", "capabilities": {declared}"#)).as_bytes())
        .expect("valid bounds")
        .plugins
        .remove(0)
        .capabilities
}

#[test]
fn memory_and_response_are_whole_mebibytes_up_to_their_ceilings() {
    assert_eq!((MEMORY_DEFAULT, MEMORY_CEILING), (64, 1024));
    assert_eq!((RESPONSE_DEFAULT, RESPONSE_CEILING), (4, 256));
    let unbounded = bounds("{}");
    assert_eq!((unbounded.memory, unbounded.response), (None, None));
    assert_eq!(unbounded.memory(), MEMORY_DEFAULT);
    let lowest = bounds(r#"{"memory": 1}"#);
    assert_eq!((lowest.memory, lowest.response), (Some(1), None));
    let highest = bounds(r#"{"memory": 1024, "response": 256}"#);
    assert_eq!((highest.memory, highest.response), (Some(1024), Some(256)));
    assert_eq!(highest.memory(), 1024);
    assert_eq!(bounds(r#"{"response": 16}"#).response, Some(16));
    assert_eq!(bounds(r#"{"memory": 32, "response": 8}"#).response, Some(8));
    assert_eq!(bounds(r#"{"response": 1}"#).response, Some(1));
    let small = bounds(r#"{"memory": 8}"#);
    assert_eq!((small.memory, small.response), (Some(8), None));
    let memory = "plugins[0].capabilities.memory: must be a whole number of MiB from 1 to 1024";
    let response = "plugins[0].capabilities.response: must be a whole number of MiB from 1 to 256";
    for (declared, expected) in [
        (r#"{"memory": 0}"#, memory),
        (r#"{"memory": 1025}"#, memory),
        (r#"{"memory": -1}"#, memory),
        (r#"{"memory": 64.5}"#, memory),
        (r#"{"memory": 64.0}"#, memory),
        (r#"{"memory": "64"}"#, memory),
        (r#"{"memory": true}"#, memory),
        (r#"{"memory": null}"#, memory),
        (r#"{"response": 0}"#, response),
        (r#"{"response": 257, "memory": 1024}"#, response),
        (r#"{"response": -1}"#, response),
        (r#"{"response": 1.5}"#, response),
        (r#"{"response": "4"}"#, response),
        (r#"{"response": false}"#, response),
        (r#"{"response": null}"#, response),
        (
            r#"{"response": 17}"#,
            "plugins[0].capabilities.response: must be at most a quarter of the plugin's memory, 16 MiB",
        ),
        (
            r#"{"memory": 32, "response": 9}"#,
            "plugins[0].capabilities.response: must be at most a quarter of the plugin's memory, 8 MiB",
        ),
        (
            r#"{"memory": 3, "response": 1}"#,
            "plugins[0].capabilities.response: must be at most a quarter of the plugin's memory, 0 MiB",
        ),
    ] {
        assert_eq!(
            content_error(&with_plugin(&format!(r#", "capabilities": {declared}"#))),
            expected,
            "{declared}"
        );
    }
}

#[test]
fn browse_is_declared_only_as_true() {
    for browse in [r#""https://example.com/""#, "false", "1", "null"] {
        assert_eq!(
            content_error(&with_plugin(&format!(
                r#", "capabilities": {{"browse": {browse}}}"#
            ))),
            "plugins[0].capabilities.browse: must be true"
        );
    }
}

#[test]
fn provides_carries_a_version_and_uses_maps_names_to_ranges() {
    let parsed = Manifest::parse(
        with_plugin(
            r#", "provides": {"version": "1.2.0"}, "uses": {"github": "^1.0.0", "auth": ">=2 <3"}"#,
        )
        .as_bytes(),
    )
    .expect("a manifest");
    let plugin = &parsed.plugins[0];
    assert_eq!(
        plugin.provides.as_ref().map(ToString::to_string).as_deref(),
        Some("1.2.0")
    );
    let used: Vec<(&str, &str)> = plugin
        .uses
        .iter()
        .map(|used| (used.name.as_str(), used.requirement.text.as_str()))
        .collect();
    assert_eq!(used, [("github", "^1.0.0"), ("auth", ">=2 <3")]);
    let cases = [
        (
            r#", "provides": "1.0.0""#,
            "plugins[0].provides: must be an object carrying a version",
        ),
        (
            r#", "provides": {}"#,
            "plugins[0].provides.version: must be a semantic version without a `v` prefix",
        ),
        (
            r#", "provides": {"version": "1"}"#,
            "plugins[0].provides.version: must be a semantic version without a `v` prefix",
        ),
        (
            r#", "provides": {"version": "1.0.0", "name": "x"}"#,
            "plugins[0].provides.name: is not a member of provides this tx knows",
        ),
        (
            r#", "uses": []"#,
            "plugins[0].uses: must be a non-empty object of plugin names and version ranges",
        ),
        (
            r#", "uses": {}"#,
            "plugins[0].uses: must be a non-empty object of plugin names and version ranges",
        ),
        (
            r#", "uses": {"notes": "^1.0.0"}"#,
            "plugins[0].uses.notes: a plugin cannot use itself",
        ),
        (
            r#", "uses": {"-bad": "^1.0.0"}"#,
            "plugins[0].uses.-bad: \"-bad\" is not a plugin name",
        ),
        (
            r#", "uses": {"github": "not a range"}"#,
            "plugins[0].uses.github: must be a version range",
        ),
        (
            r#", "uses": {"github": 1}"#,
            "plugins[0].uses.github: must be a version range",
        ),
    ];
    for (fields, expected) in cases {
        assert_eq!(content_error(&with_plugin(fields)), expected, "{fields}");
    }
}

#[test]
fn web_uses_maps_names_to_ranges_for_the_browser_module_alone() {
    let faced = |fields: &str| with_plugin(&format!(r#", "web": "face.ts"{fields}"#));
    let parsed = Manifest::parse(
        faced(
            r#", "uses": {"github": "^1.0.0"}, "webUses": {"widgets": "^1.0.0", "icons": ">=2 <3"}"#,
        )
        .as_bytes(),
    )
    .expect("a manifest");
    let named = |used: &[Use]| -> Vec<(String, String)> {
        used.iter()
            .map(|used| (used.name.clone(), used.requirement.text.clone()))
            .collect()
    };
    let pair = |name: &str, range: &str| (name.to_owned(), range.to_owned());
    let plugin = &parsed.plugins[0];
    assert_eq!(named(&plugin.uses), [pair("github", "^1.0.0")]);
    assert_eq!(
        named(&plugin.web_uses),
        [pair("widgets", "^1.0.0"), pair("icons", ">=2 <3")]
    );
    let without = Manifest::parse(faced("").as_bytes()).expect("a manifest");
    assert_eq!(without.plugins[0].web_uses, Vec::new());
    assert_eq!(
        content_error(&with_plugin(r#", "webUses": {"widgets": "^1.0.0"}"#)),
        "plugins[0].webUses: needs a web, the browser module it is for"
    );
    for (fields, expected) in [
        (
            r#", "webUses": []"#,
            ": must be a non-empty object of plugin names and version ranges",
        ),
        (
            r#", "webUses": {}"#,
            ": must be a non-empty object of plugin names and version ranges",
        ),
        (
            r#", "webUses": {"notes": "^1.0.0"}"#,
            ".notes: a plugin cannot use itself",
        ),
        (
            r#", "webUses": {"-bad": "^1.0.0"}"#,
            ".-bad: \"-bad\" is not a plugin name",
        ),
        (
            r#", "webUses": {"widgets": "not a range"}"#,
            ".widgets: must be a version range",
        ),
        (
            r#", "uses": {"widgets": "^1.0.0"}, "webUses": {"icons": "^1.0.0", "widgets": "^2.0.0"}"#,
            ".widgets: is already in uses, which counts for the browser module too",
        ),
    ] {
        assert_eq!(
            content_error(&faced(fields)),
            format!("plugins[0].webUses{expected}"),
            "{fields}"
        );
    }
}

#[test]
fn compatibility_fields_are_validated() {
    let valid = format!(
        r#"{{"version": "1.4.0", "tx": "^3.0.0", "unknown": 1, "versions": [{{"version": "1.3.0", "ref": "{}", "tx": ">=3", "note": "x"}}, {{"version": "1.4.0", "ref": "{}", "tx": "*"}}], "plugins": [{}]}}"#,
        "a".repeat(40),
        "0".repeat(64),
        plugin("a", "a.ts")
    );
    let parsed = Manifest::parse(valid.as_bytes()).expect("a valid manifest");
    let unjudged = valid.replace(r#""plugins": ["#, r#""plugins": [1, "#);
    assert_eq!(content_error(&unjudged), "plugins[0]: must be an object");
    assert_eq!(
        Declaration::parse(unjudged.as_bytes()),
        Ok(Declaration {
            version: parsed.version.clone(),
            tx: parsed.tx.clone(),
            versions: parsed.versions.clone(),
        })
    );
    assert_eq!(
        parsed.version.map(|version| version.to_string()).as_deref(),
        Some("1.4.0")
    );
    assert_eq!(parsed.tx.map(|tx| tx.text).as_deref(), Some("^3.0.0"));
    let history: Vec<(String, String, String)> = parsed
        .versions
        .iter()
        .map(|release| {
            (
                release.version.to_string(),
                release.commit.clone(),
                release.tx.text.clone(),
            )
        })
        .collect();
    assert_eq!(
        history,
        vec![
            ("1.3.0".to_owned(), "a".repeat(40), ">=3".to_owned()),
            ("1.4.0".to_owned(), "0".repeat(64), "*".to_owned()),
        ]
    );
    let commit = "b".repeat(40);
    let cases = [
        (
            r#""version": 1"#.to_owned(),
            "version: must be a semantic version without a `v` prefix",
        ),
        (
            r#""version": "v1.0.0""#.to_owned(),
            "version: must be a semantic version without a `v` prefix",
        ),
        (
            r#""tx": "^3.0.0 garbage""#.to_owned(),
            "tx: must be a version range",
        ),
        (r#""tx": "  ""#.to_owned(), "tx: must be a version range"),
        (r#""tx": 3"#.to_owned(), "tx: must be a version range"),
        (r#""versions": {}"#.to_owned(), "versions: must be an array"),
        (
            r#""versions": [1]"#.to_owned(),
            "versions[0]: must be an object",
        ),
        (
            r#""versions": [{}]"#.to_owned(),
            "versions[0].version: must be a semantic version without a `v` prefix",
        ),
        (
            r#""versions": [{"version": "1.0.0", "ref": "abc1234", "tx": "*"}]"#.to_owned(),
            "versions[0].ref: must be a full commit name in lowercase hexadecimal",
        ),
        (
            format!(
                r#""versions": [{{"version": "1.0.0", "ref": "{}", "tx": "*"}}]"#,
                "A".repeat(40)
            ),
            "versions[0].ref: must be a full commit name in lowercase hexadecimal",
        ),
        (
            format!(r#""versions": [{{"version": "1.0.0", "ref": "{commit}"}}]"#),
            "versions[0].tx: must be a version range",
        ),
        (
            format!(
                r#""versions": [{{"version": "1.4.0+a", "ref": "{commit}", "tx": "*"}}, {{"version": "1.4.0+b", "ref": "{commit}", "tx": "*"}}]"#
            ),
            "versions[1].version: 1.4.0 repeats the version of versions[0]",
        ),
    ];
    for (fields, expected) in cases {
        let text = format!(r#"{{{fields}, "plugins": [{}]}}"#, plugin("a", "a.ts"));
        assert_eq!(content_error(&text), expected, "{fields}");
        assert_eq!(
            Declaration::parse(text.as_bytes()),
            Err(ManifestError::Content(expected.to_owned())),
            "{fields}"
        );
    }
}

#[test]
fn manifest_versions_follow_semantic_versioning_without_npm_limits() {
    let commit = "c".repeat(40);
    let long = format!("1.0.0-{}", "a".repeat(300));
    let text = format!(
        r#"{{"version": "{long}", "versions": [{{"version": "9007199254740993.0.0", "ref": "{commit}", "tx": "*"}}, {{"version": "9007199254740992.0.0", "ref": "{commit}", "tx": "*"}}, {{"version": "1.0.0-99999999999999999999", "ref": "{commit}", "tx": "*"}}, {{"version": "1.0.0-99999999999999999998", "ref": "{commit}", "tx": "*"}}], "plugins": [{}]}}"#,
        plugin("a", "a.ts")
    );
    let parsed = Manifest::parse(text.as_bytes()).expect("a valid manifest");
    assert_eq!(
        parsed.version.map(|version| version.to_string()),
        Some(long)
    );
    let duplicate = format!(
        r#"{{"versions": [{{"version": "99999999999999999999.0.0", "ref": "{commit}", "tx": "*"}}, {{"version": "99999999999999999999.0.0+b", "ref": "{commit}", "tx": "*"}}], "plugins": [{}]}}"#,
        plugin("a", "a.ts")
    );
    assert_eq!(
        content_error(&duplicate),
        "versions[1].version: 99999999999999999999.0.0 repeats the version of versions[0]"
    );
}

#[test]
fn errors_describe_themselves() {
    assert_eq!(
        ManifestError::Missing.to_string(),
        format!("no manifest at {MANIFEST}")
    );
    assert_eq!(
        ManifestError::Path("x".to_owned()).to_string(),
        format!("invalid manifest {MANIFEST}: x")
    );
}

#[test]
fn a_manifest_that_cannot_be_read_is_told_without_the_cause() {
    let sandbox = Sandbox::new();
    let root = sandbox.directory("market", &[(MANIFEST, "{}")]);
    let closed = fs::Permissions::from_mode(0o000);
    fs::set_permissions(root.join(MANIFEST), closed).expect("a closed file");
    let error = Manifest::load(&root).expect_err("the manifest cannot be read");
    let told = format!("invalid manifest {MANIFEST}: {MANIFEST} cannot be read");
    assert_eq!(error.told(), told);
    assert!(error.to_string().starts_with(&format!("{told}: ")));
}

#[test]
fn entries_must_resolve_to_files_inside_the_marketplace() {
    let sandbox = Sandbox::new();
    sandbox.write("outside.ts", "");
    let root = sandbox.directory(
        "market",
        &[
            (MANIFEST, &manifest(&plugin("a", "a/index.ts"))),
            ("a/index.ts", ""),
            ("dir/x", ""),
        ],
    );
    symlink(sandbox.path("outside.ts"), root.join("escape.ts")).expect("a symbolic link");
    assert!(Manifest::load(&root).is_ok());
    let cases = [
        ("missing.ts", "does not resolve to a file"),
        ("escape.ts", "resolves outside the marketplace"),
        ("dir", "is not a regular file"),
    ];
    for (entry, expected) in cases {
        fs::write(root.join(MANIFEST), manifest(&plugin("a", entry))).expect("a manifest");
        match Manifest::load(&root) {
            Err(error @ (ManifestError::Path(_) | ManifestError::Unread { .. })) => {
                assert!(error.told().contains(expected), "{error}");
            }
            other => panic!("expected a path error for {entry}, got {other:?}"),
        }
    }
}

#[test]
fn the_manifest_file_itself_must_resolve_inside_the_marketplace() {
    let sandbox = Sandbox::new();
    let root = sandbox.directory("market", &[("a.ts", "")]);
    assert_eq!(Manifest::load(&root), Err(ManifestError::Missing));
    let outside = sandbox.write("outside.json", &manifest(&plugin("a", "a.ts")));
    fs::create_dir_all(root.join(".tx")).expect("a manifest directory");
    symlink(&outside, root.join(MANIFEST)).expect("a symbolic link");
    assert!(
        matches!(Manifest::load(&root), Err(ManifestError::Path(message)) if message.contains("outside"))
    );
    fs::remove_file(root.join(MANIFEST)).expect("the link is removed");
    fs::create_dir_all(root.join(MANIFEST)).expect("a directory where the manifest belongs");
    assert!(
        matches!(Manifest::load(&root), Err(ManifestError::Path(message)) if message.contains("regular file"))
    );
    assert!(matches!(
        Manifest::load(&sandbox.path("absent")),
        Err(error) if error.told() == format!("invalid manifest {MANIFEST}: the marketplace directory cannot be resolved")
    ));
}

fn web(declared: &str) -> String {
    manifest(&format!(r#"{{"name": "clock", "web": {declared}}}"#))
}

#[test]
fn a_plugin_carries_an_entry_a_browser_module_or_both() {
    let parsed = Manifest::parse(
        manifest(
            r#"{"name": "a", "entry": "a/index.ts"},
               {"name": "b", "web": "./b/../c/page.ts"},
               {"name": "c", "entry": "c/index.ts", "web": {
                   "module": "pages/c.ts",
                   "styles": ["styles/one.css", "two.css"],
                   "types": "types/c.d.ts",
                   "sandbox": true
               }},
               {"name": "d", "web": {"module": "d.ts", "sandbox": false}}"#,
        )
        .as_bytes(),
    )
    .expect("a valid manifest");
    let module = |module: &str| Module {
        module: module.to_owned(),
        styles: Vec::new(),
        types: None,
        sandbox: false,
    };
    let declared: Vec<_> = parsed
        .plugins
        .iter()
        .map(|plugin| (plugin.entry.as_deref(), plugin.web.clone()))
        .collect();
    assert_eq!(
        declared,
        [
            (Some("a/index.ts"), None),
            (None, Some(module("./b/../c/page.ts"))),
            (
                Some("c/index.ts"),
                Some(Module {
                    module: String::from("pages/c.ts"),
                    styles: vec![String::from("styles/one.css"), String::from("two.css")],
                    types: Some(String::from("types/c.d.ts")),
                    sandbox: true,
                })
            ),
            (None, Some(module("d.ts"))),
        ]
    );
    assert_eq!(parsed.plugins[1].entry_directory(), None);
    assert_eq!(parsed.plugins[1].directories(), [PathBuf::from("c")]);
    assert_eq!(
        parsed.plugins[2].directories(),
        ["c", "pages", "styles", "", "types"].map(PathBuf::from)
    );
    assert_eq!(
        content_error(&manifest(r#"{"name": "a"}"#)),
        "plugins[0]: must carry an entry, a web, or both"
    );
    assert_eq!(
        content_error(&manifest(r#"{"name": "a", "entry": null, "web": "a.ts"}"#)),
        "plugins[0].entry: must be a non-empty relative path inside the marketplace"
    );
}

#[test]
fn a_browser_module_of_any_other_shape_is_refused() {
    for shape in ["1", "null", "true", "[\"a.ts\"]"] {
        assert_eq!(
            content_error(&web(shape)),
            "plugins[0].web: must be a path or an object carrying a module",
            "{shape}"
        );
    }
    let path = "a non-empty relative path inside the marketplace";
    for (declared, expected) in [
        ("{}", format!("module: must be {path}")),
        (r#"{"module": 1}"#, format!("module: must be {path}")),
        (
            r#"{"module": "a.ts", "style": ["a.css"]}"#,
            String::from("style: is not a member of web this tx knows"),
        ),
        (
            r#"{"module": "a.ts", "styles": []}"#,
            format!("styles: must be a non-empty array of {path}"),
        ),
        (
            r#"{"module": "a.ts", "styles": "a.css"}"#,
            format!("styles: must be a non-empty array of {path}"),
        ),
        (
            r#"{"module": "a.ts", "styles": ["a.css", 1]}"#,
            format!("styles[1]: must be {path}"),
        ),
        (
            r#"{"module": "a.ts", "types": ["a.d.ts"]}"#,
            format!("types: must be {path}"),
        ),
        (
            r#"{"module": "a.ts", "sandbox": "yes"}"#,
            String::from("sandbox: must be a boolean"),
        ),
    ] {
        assert_eq!(
            content_error(&web(declared)),
            format!("plugins[0].web.{expected}"),
            "{declared}"
        );
    }
    for outside in ["", "/etc/passwd", "a/../../outside.ts"] {
        for (declared, field) in [
            (format!(r#""{outside}""#), "web"),
            (format!(r#"{{"module": "{outside}"}}"#), "web.module"),
            (
                format!(r#"{{"module": "a.ts", "styles": ["{outside}"]}}"#),
                "web.styles[0]",
            ),
            (
                format!(r#"{{"module": "a.ts", "types": "{outside}"}}"#),
                "web.types",
            ),
        ] {
            assert_eq!(
                content_error(&web(&declared)),
                format!("plugins[0].{field}: must be {path}")
            );
        }
    }
}

#[test]
fn every_file_a_browser_module_names_must_resolve_inside_the_marketplace() {
    let sandbox = Sandbox::new();
    sandbox.write("outside.ts", "");
    let root = sandbox.directory("market", &[("a.ts", ""), ("dir/x", "")]);
    symlink(sandbox.path("outside.ts"), root.join("escape.ts")).expect("a symbolic link");
    let load = |declared: &str| {
        fs::create_dir_all(root.join(".tx")).expect("a manifest directory");
        fs::write(root.join(MANIFEST), web(declared)).expect("a manifest");
        Manifest::load(&root)
    };
    assert!(load(r#"{"module": "a.ts", "styles": ["a.ts"], "types": "a.ts"}"#).is_ok());
    for (path, expected) in [
        ("missing.ts", "does not resolve to a file"),
        ("escape.ts", "resolves outside the marketplace"),
        ("dir", "is not a regular file"),
    ] {
        for (declared, field) in [
            (format!(r#""{path}""#), "web.module"),
            (
                format!(r#"{{"module": "a.ts", "styles": ["a.ts", "{path}"]}}"#),
                "web.styles[1]",
            ),
            (
                format!(r#"{{"module": "a.ts", "types": "{path}"}}"#),
                "web.types",
            ),
        ] {
            let message = match load(&declared) {
                Err(error @ (ManifestError::Path(_) | ManifestError::Unread { .. })) => {
                    error.told()
                }
                other => panic!("expected a path error for {declared}, got {other:?}"),
            };
            assert!(
                message.contains(&format!("plugins[0].{field} {path:?}: {expected}")),
                "{message}"
            );
        }
    }
}
