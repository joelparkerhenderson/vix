//! HL7 v2 (ER7, "pipe-and-hat") message support for Vix: a lenient parser, a
//! numbered field view, an acknowledgement reader, pure MLLP framing and -- behind
//! the `net` feature -- a blocking TCP sender, plaintext or inside TLS
//! (`tls`, with optional mutual TLS and a certificate pin).
//!
//! The core is pure: [`Message::parse`] never fails and never panics, [`mllp`]
//! only moves bytes between buffers, and nothing here logs or writes to disk,
//! because HL7 messages routinely carry protected health information (PHI).
//! The only I/O is the opt-in `net` module, which dials exactly the endpoint
//! the caller names.
//!
//! See `crates/vix-hl7/spec/index.md`.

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

mod ack;
pub mod charset;
mod escape;
mod message;
pub mod mllp;
#[cfg(feature = "net")]
pub mod net;
mod panel;
mod path;
#[cfg(feature = "net")]
pub mod tls;
mod view;

pub use ack::{Ack, AckCode, Correlation, StageOutcome, control_id_of};
pub use charset::{
    Charset, Declared, Decoded, Reply, Unencodable, WireError, decode_message, encode_message,
    hex_dump,
};
pub use escape::{escape, unescape};
pub use message::{Component, Delimiters, Field, Message, Repetition, Segment};
pub use panel::Panel;
pub use path::{Path, PathError};
pub use view::{Row, RowKind, pretty, rows};
