//! The `http` capability's absent half for the FHIR client (T684): no network
//! layer, so sending is a no-op (the request action is also refused up front by
//! `run_action`'s capability check) and paging says `http` is missing (T811).
//! The Bundle viewer itself is in every build.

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

use super::App;

impl App {
    /// No FHIR requests in this build.
    pub(super) fn fhir_send(&mut self, _input: &str) {
        debug_assert!(self.layout.fhir_bundle.width < u16::MAX);
    }

    /// No FHIR write confirmation in this build (T807).
    pub(super) fn fhir_confirm_key(&mut self, _key: vix_input::KeyEvent) -> bool {
        debug_assert!(self.layout.fhir_bundle.width < u16::MAX);
        false
    }

    /// No network state to forget in this build (T805).
    pub(super) fn fhir_net_forget(&mut self) {
        debug_assert!(self.layout.fhir_bundle.width < u16::MAX);
    }

    /// No paging in this build: following a `next` link is remote, so `n`
    /// in the Bundle viewer says the `http` capability is missing (T811).
    pub(super) fn fhir_follow_next(&mut self) {
        self.messages.warn(
            t!(
                "msg.capability_missing",
                name = crate::capability::Capability::Http.name()
            )
            .to_string(),
        );
    }
}
