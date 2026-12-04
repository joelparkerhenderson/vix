//! The dependency view (T939, `spec/ide-parity` IDE-25): **Project →
//! Dependencies…** lists what the workspace's manifests declare, with the
//! version each lock file pins, in the shared pick-one overlay; Enter opens
//! the manifest at the declaring line.
//!
//! The parsing is `vix_tasks::deps`; this module only reads the files
//! through the workspace authority and builds the rows. Nothing here opens
//! a network connection: versions come from lock files on disk only.

#![cfg_attr(
    not(test),
    deny(
        clippy::arithmetic_side_effects,
        clippy::integer_division,
        clippy::modulo_arithmetic,
        clippy::as_conversions,
        clippy::indexing_slicing,
        clippy::string_slice
    )
)]

use crate::geo::Geo;

use vix_tasks::deps::{self, Dependency};

use super::App;
use super::ide_parity::{ChoiceList, ChoicePurpose};

impl App {
    /// **Project → Dependencies…** (`project.dependencies`): list the
    /// declared dependencies, or say there is no manifest to read.
    pub(super) fn open_dependency_view(&mut self) {
        self.build_file_index();
        let root = self.root.clone();
        let files: Vec<String> = self
            .file_index
            .iter()
            .filter_map(|p| p.strip_prefix(&root).ok())
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .collect();
        let refs: Vec<&str> = files.iter().map(String::as_str).collect();
        let auth = crate::authority::current();
        let read = |rel: &str| auth.read_to_string_guarded(&root.join(rel)).ok();
        let found = deps::scan(&refs, &read);
        if found.is_empty() {
            self.status = t!("status.dependencies_none").to_string();
            return;
        }
        let rows = found.iter().map(dependency_row).collect();
        let places = found
            .iter()
            .map(|d| (root.join(&d.manifest), d.line.plus(1)))
            .collect();
        self.status = t!("status.dependencies_n", n = found.len()).to_string();
        self.choice_list = Some(ChoiceList {
            panel: vix_choice_list::Panel::new(
                t!("ui.dependencies", n = found.len()).to_string(),
                t!("ui.dependencies_hint").to_string(),
                rows,
            ),
            purpose: ChoicePurpose::Dependencies { places },
        });
    }
}

/// One row: name, requirement, source, features, optional, the locked
/// version, then the section and the manifest's `path:line`.
fn dependency_row(d: &Dependency) -> String {
    let mut parts: Vec<String> = vec![d.name.clone()];
    if !d.requirement.is_empty() {
        parts.push(d.requirement.clone());
    }
    if let Some(source) = &d.source {
        parts.push(format!("({source})"));
    }
    if !d.features.is_empty() {
        parts.push(format!("+{}", d.features.join(",")));
    }
    if d.optional {
        parts.push(t!("ui.dependency_optional").to_string());
    }
    parts.push(match &d.locked {
        Some(version) => t!("ui.dependency_locked", version = version).to_string(),
        None => t!("ui.dependency_unlocked").to_string(),
    });
    parts.push(format!(
        "[{}]  {}:{}",
        d.section,
        d.manifest,
        d.line.plus(1)
    ));
    parts.join("  ")
}
