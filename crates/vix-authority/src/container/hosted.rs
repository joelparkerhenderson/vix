//! Container names on an SSH host (T798): `ssh+docker://` and
//! `ssh+podman://`, parsed into an [`SshContainerTarget`].
//!
//! Pure string handling, always compiled. The name is an `ssh://` login
//! followed by a `docker://` (`podman://`) name, and each half goes through
//! its own strict parser ([`SshTarget::parse`], [`ContainerTarget::parse`]),
//! so nothing option-shaped or shell-active reaches either command line.
//! The authority is `SshContainerAuthority` (the `ssh` feature). Owning
//! spec: `crates/vix-authority/spec/container/index.md`.

use super::target::{ContainerTarget, ExecKind};
use crate::ssh::{SshTarget, TargetError};

/// A Docker or Podman container on a machine reached over SSH: the host
/// (its path unused) and the container, with the path inside it.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct SshContainerTarget {
    /// The SSH login: user, host and port.
    pub host: SshTarget,
    /// The container on that host, its user and the path inside.
    pub container: ContainerTarget,
}

/// The URL scheme prefix for `kind`'s containers on an SSH host.
fn scheme(kind: ExecKind) -> Option<&'static str> {
    match kind {
        ExecKind::Docker => Some("ssh+docker://"),
        ExecKind::Podman => Some("ssh+podman://"),
        _ => None,
    }
}

impl SshContainerTarget {
    /// `container` on `host`.
    ///
    /// # Errors
    /// [`TargetError::BadName`] unless the container is a Docker or Podman
    /// one (`kubectl` and `wsl.exe` reach their own remote ends).
    pub fn new(host: SshTarget, container: ContainerTarget) -> Result<Self, TargetError> {
        if scheme(container.kind).is_none() {
            return Err(TargetError::BadName);
        }
        Ok(Self { host, container })
    }

    /// Whether `name` uses one of these forms (it may still fail to parse).
    #[must_use]
    pub fn is_ssh_container(name: &str) -> bool {
        name.starts_with("ssh+docker://") || name.starts_with("ssh+podman://")
    }

    /// Parse `ssh+docker://[user@]host[:port]/[cuser@]container[/path]` (or
    /// `ssh+podman://…`). The part before the first `/` is the SSH login,
    /// the rest the container name and path, `%`-decoded as in
    /// `docker://`.
    ///
    /// # Examples
    /// ```
    /// use vix_authority::container::SshContainerTarget;
    /// let t = SshContainerTarget::parse("ssh+docker://me@box:2222/dev@abc123/workspaces/app").unwrap();
    /// assert_eq!(t.host.host, "box");
    /// assert_eq!(t.container.name, "abc123");
    /// assert_eq!(t.container.path, "/workspaces/app");
    /// assert_eq!(t.label(), "me@box:2222 → docker:dev@abc123");
    /// assert_eq!(SshContainerTarget::parse(&t.to_url()).unwrap(), t);
    /// ```
    ///
    /// # Errors
    /// A [`TargetError`] naming the bad part; [`TargetError::NotRemote`] for
    /// another form, [`TargetError::BadName`] for no container.
    pub fn parse(text: &str) -> Result<Self, TargetError> {
        let (kind, rest) = [ExecKind::Docker, ExecKind::Podman]
            .into_iter()
            .find_map(|k| scheme(k).and_then(|s| text.strip_prefix(s)).map(|r| (k, r)))
            .ok_or(TargetError::NotRemote)?;
        let (login, inside) = rest.split_once('/').ok_or(TargetError::BadName)?;
        if login.is_empty() {
            return Err(TargetError::MissingHost);
        }
        if inside.is_empty() {
            return Err(TargetError::BadName);
        }
        let host = SshTarget::parse(&format!("ssh://{login}"))?;
        let container = ContainerTarget::parse(&format!("{}://{inside}", kind.scheme()))?;
        Self::new(host, container)
    }

    /// The canonical name; round-trips through [`SshContainerTarget::parse`].
    /// It is the session key, so trust is per host, container and path.
    #[must_use]
    pub fn to_url(&self) -> String {
        let mut host = self.host.clone();
        host.path = "/".into();
        let login = host.to_url();
        let login = login
            .strip_prefix("ssh://")
            .and_then(|l| l.strip_suffix('/'))
            .unwrap_or(&login);
        let inside = self.container.to_url();
        let prefix = format!("{}://", self.container.kind.scheme());
        let inside = inside.strip_prefix(&prefix).unwrap_or(&inside);
        let scheme = scheme(self.container.kind).unwrap_or("ssh+docker://");
        format!("{scheme}{login}/{inside}")
    }

    /// Both hops, for the status bar and messages: `user@host:port →
    /// docker:user@container`.
    #[must_use]
    pub fn label(&self) -> String {
        format!("{} → {}", ssh_label(&self.host), self.container.label())
    }

    /// The SSH hop alone: `user@host:port`.
    #[must_use]
    pub fn host_label(&self) -> String {
        ssh_label(&self.host)
    }
}

/// `user@host:port` for an SSH target (the parts it names).
pub(crate) fn ssh_label(t: &SshTarget) -> String {
    let mut label = String::new();
    if let Some(user) = &t.user {
        label.push_str(user);
        label.push('@');
    }
    label.push_str(&t.host);
    if let Some(port) = t.port {
        label.push(':');
        label.push_str(&port.to_string());
    }
    label
}

impl std::fmt::Display for SshContainerTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.to_url())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "tests fail loudly on a broken fixture")]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip() {
        for name in [
            "ssh+docker://box/web/srv",
            "ssh+docker://me@box:2222/dev@abc123/workspaces/my%20app",
            "ssh+podman://[::1]:22/api/~",
            "ssh+podman://box/1000:1000@api/~/src",
        ] {
            let t = SshContainerTarget::parse(name).unwrap();
            assert!(SshContainerTarget::is_ssh_container(name));
            assert_eq!(SshContainerTarget::parse(&t.to_url()).unwrap(), t, "{name}");
        }
        let t = SshContainerTarget::parse("ssh+docker://box/web").unwrap();
        assert_eq!(t.container.path, "~");
        assert_eq!(t.to_url(), "ssh+docker://box/web/~");
        assert_eq!(t.label(), "box → docker:web");
        assert_eq!(t.host_label(), "box");
        assert_eq!(t.to_string(), t.to_url());
    }

    #[test]
    fn hostile_or_incomplete_names_are_refused() {
        for (name, err) in [
            ("ssh+docker://box", TargetError::BadName),
            ("ssh+docker://box/", TargetError::BadName),
            ("ssh+docker:///web/x", TargetError::MissingHost),
            ("ssh+docker://-oProxyCommand=x/web/x", TargetError::BadHost),
            ("ssh+docker://box/-it/x", TargetError::BadName),
            ("ssh+docker://box/a;b/x", TargetError::BadName),
            ("ssh+docker://box/-u@web/x", TargetError::BadUser),
            ("ssh+k8s://box/ns/pod/ctr", TargetError::NotRemote),
            ("docker://web/x", TargetError::NotRemote),
        ] {
            assert_eq!(SshContainerTarget::parse(name), Err(err), "{name}");
        }
        let k8s = ContainerTarget::kubernetes("ns", "pod", "ctr").unwrap();
        assert_eq!(
            SshContainerTarget::new(SshTarget::new("box").unwrap(), k8s),
            Err(TargetError::BadName)
        );
    }
}
