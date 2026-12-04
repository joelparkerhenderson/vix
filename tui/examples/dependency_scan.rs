//! The dependency parser behind the Dependencies view (T828, T939):
//! `vix_tasks::deps::scan` reads a project's manifests (here a Cargo
//! workspace root, a `package.json` and a `go.mod`) and pins each
//! declaration to the version its lock file names. It reads through a
//! closure you pass, so it never touches a disk or the network itself.
//!
//! Self-checking: it panics unless each dependency comes back with its
//! section, requirement, features and locked version.
//!
//! Run with: `cargo run --example dependency_scan`
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]
#![warn(clippy::pedantic)]

use std::collections::BTreeMap;

use vix::tasks::deps::scan;

fn main() {
    let project: BTreeMap<&str, &str> = BTreeMap::from([
        (
            "Cargo.toml",
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n\n[dependencies]\nserde = { version = \"1\", features = [\"derive\"] }\nregex = \"1.10\"\n\n[dev-dependencies]\ninsta = \"1\"\n",
        ),
        (
            "Cargo.lock",
            "version = 4\n\n[[package]]\nname = \"insta\"\nversion = \"1.43.1\"\n\n[[package]]\nname = \"regex\"\nversion = \"1.10.6\"\n\n[[package]]\nname = \"serde\"\nversion = \"1.0.219\"\n",
        ),
        (
            "package.json",
            "{\n  \"name\": \"demo\",\n  \"dependencies\": { \"left-pad\": \"^1.3.0\" },\n  \"devDependencies\": { \"typescript\": \"~5.4.0\" }\n}\n",
        ),
        (
            "go.mod",
            "module example.com/demo\n\ngo 1.22\n\nrequire (\n\tgithub.com/pkg/errors v0.9.1\n\tgolang.org/x/text v0.14.0 // indirect\n)\n",
        ),
    ]);
    let files: Vec<&str> = project.keys().copied().collect();
    let deps = scan(&files, &|path| project.get(path).map(|t| (*t).to_string()));

    for d in &deps {
        println!(
            "{:<6} {:<14} {:<22} {:<10} locked={:<10} line {}",
            d.ecosystem.name(),
            d.manifest,
            format!("{} [{}]", d.name, d.section),
            d.requirement,
            d.locked.as_deref().unwrap_or("-"),
            d.line + 1
        );
    }
    let find = |name: &str| {
        deps.iter()
            .find(|d| d.name == name)
            .unwrap_or_else(|| panic!("{name} found"))
    };

    let serde = find("serde");
    assert_eq!(
        (serde.section.as_str(), serde.requirement.as_str()),
        ("dependencies", "1")
    );
    assert_eq!(serde.features, ["derive"]);
    assert_eq!(serde.locked.as_deref(), Some("1.0.219"));
    assert_eq!(serde.line, 5, "0-based line of the declaration");
    assert_eq!(find("insta").section, "dev-dependencies");
    assert_eq!(find("regex").locked.as_deref(), Some("1.10.6"));
    assert_eq!(find("typescript").section, "devDependencies");
    assert_eq!(find("left-pad").requirement, "^1.3.0");
    assert_eq!(find("github.com/pkg/errors").requirement, "v0.9.1");
    assert_eq!(deps.len(), 7);
    println!("ok: dependency_scan");
}
