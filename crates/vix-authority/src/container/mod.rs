//! Container authorities (T718): a running Docker, Podman or nerdctl container, a
//! container in a Kubernetes pod, or a WSL distribution as the workspace.
//!
//! [`ContainerTarget`] parses `docker://[user@]container/path`,
//! `podman://…`, `nerdctl://…` (T718c), `k8s://namespace/pod/container/path` and
//! `wsl://[user@]distribution/path`; it is pure and always built, as is
//! [`pick`], which lists Kubernetes containers and WSL distributions for the
//! Open Remote dialog (T718c).
//! `ContainerAuthority` (the `ssh` feature) is the SSH authority's
//! `ShellAuthority` over an `ExecTransport`: the same scripts, quoting,
//! error codes and remote agent, run through the engine's `exec` instead of
//! `ssh`. [`SshContainerTarget`] (`ssh+docker://host/container/path`, T798)
//! names a Docker or Podman container on an SSH host; its
//! `SshContainerAuthority` chains both hops in one transport. See
//! `crates/vix-authority/spec/container/index.md`.

#[cfg(feature = "ssh")]
mod exec;
mod hosted;
pub mod pick;
#[cfg(feature = "ssh")]
mod ssh_exec;
mod target;

#[cfg(feature = "ssh")]
pub use exec::{ContainerAuthority, ExecOptions, ExecTransport};
pub use hosted::SshContainerTarget;
pub(crate) use hosted::ssh_label as hosted_ssh_label;
#[cfg(feature = "ssh")]
pub use ssh_exec::{SshContainerAuthority, SshExecTransport};
pub use target::{ContainerTarget, ExecKind};
