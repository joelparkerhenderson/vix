//! Finding, uploading and starting the remote agent for a shell authority
//! (`SshAuthority`, T717; `ContainerAuthority`, T718).
//!
//! One shell round trip reports the remote `uname -sm` and every candidate
//! `vix` (the per-user cache, then `PATH`) with its `--version --json`. A
//! candidate of exactly this version is started with `--remote-agent`. With
//! [`AgentMode::Upload`], and only when the remote system and machine match
//! this one, the local binary is uploaded to the cache through a temporary
//! name, its SHA-256 checked *on the remote side* against the local hash,
//! and only then made executable, run once to confirm its version, and
//! renamed into place.

use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::authority::{ShellAuthority, code};
use super::quote::{bytes_path, path_bytes, sh_quote};
use super::transport::Transport;
use crate::agent::{AgentClient, VERSION};

/// Whether connecting (`SshAuthority::connect`,
/// `ContainerAuthority::connect`) tries the remote agent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum AgentMode {
    /// Never: every operation is a shell script (T712's behavior).
    #[default]
    Off,
    /// Use a `vix` of exactly this version already on the remote machine
    /// (its `PATH`, or the per-user agent cache); never upload one.
    Installed,
    /// As [`AgentMode::Installed`], and when there is none, upload this
    /// binary to the remote cache (same operating system and machine only,
    /// checksum-verified).
    Upload,
}

impl AgentMode {
    /// The mode a `remote_agent` setting names: `"off"`, `"installed"` or
    /// `"upload"` (case-insensitive). Anything else is `Installed`, which
    /// never writes to the remote machine.
    #[must_use]
    pub fn from_setting(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "off" => Self::Off,
            "upload" => Self::Upload,
            _ => Self::Installed,
        }
    }
}

/// What became of the remote agent on the last connect.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum AgentStatus {
    /// Not tried ([`AgentMode::Off`], or not connected yet).
    #[default]
    Off,
    /// Running: file operations go through it.
    Running {
        /// The remote `vix` that runs it.
        path: PathBuf,
        /// It was uploaded on this connect.
        uploaded: bool,
    },
    /// No `vix` of this version on the remote machine, and uploading was
    /// not allowed.
    NotInstalled,
    /// It could not be used (why, in English, untranslated); shell scripts
    /// are used instead.
    Unavailable(String),
}

/// The remote cache directory for this version, as `sh` text (no quotes
/// needed around `$c`'s use): `${XDG_CACHE_HOME:-$HOME/.cache}/vix/agent/V`,
/// ignoring a relative `XDG_CACHE_HOME` as the XDG spec says to.
fn cache_dir_script() -> String {
    format!(
        "v={}\nc=${{XDG_CACHE_HOME:-}}\ncase $c in /*) ;; *) c=$HOME/.cache ;; esac\n\
         d=$c/vix/agent/$v\n",
        String::from_utf8_lossy(&sh_quote(VERSION.as_bytes()))
    )
}

/// The probe: `uname -sm`, the C library of a Linux host (`musl`, `gnu`
/// or nothing, T801), then each runnable candidate's path and
/// `--version --json`, all NUL-separated.
fn probe_script() -> String {
    format!(
        "{}printf '%s\\000' \"$(uname -sm 2>/dev/null)\"\n\
         l=\n\
         if [ \"$(uname -s 2>/dev/null)\" = Linux ]; then\n\
           if [ -e /etc/alpine-release ] || ls /lib/ld-musl-* >/dev/null 2>&1; then l=musl\n\
           elif ldd --version 2>&1 | grep -qi musl; then l=musl\n\
           elif getconf GNU_LIBC_VERSION >/dev/null 2>&1 || ls /lib*/ld-linux* /lib/*/ld-linux* >/dev/null 2>&1; then l=gnu\n\
           fi\n\
         fi\n\
         printf '%s\\000' \"$l\"\n\
         for x in \"$d/vix\" \"$(command -v vix 2>/dev/null)\"; do\n\
           case $x in /*) ;; *) continue ;; esac\n\
           [ -f \"$x\" ] && [ -x \"$x\" ] || continue\n\
           j=$(\"$x\" --version --json 2>/dev/null </dev/null) || continue\n\
           printf '%s\\000%s\\000' \"$x\" \"$j\"\n\
         done\nexit 0\n",
        cache_dir_script()
    )
}

/// The upload: stdin into an exclusive temp file in a private cache
/// directory, SHA-256 compared with `hash` remotely, then made executable,
/// run once (`--version --json` must name this version) and renamed to
/// `$d/vix`, whose path it prints.
fn upload_script(hash: &str, token: &str) -> String {
    format!(
        "{}umask 077\nmkdir -p -- \"$d\" || exit 1\n\
         [ -d \"$d\" ] && ! [ -h \"$d\" ] && [ -O \"$d\" ] || exit 101\n\
         chmod 700 \"$d\" || exit 1\n\
         t=\"$d\"/{token}\n\
         (set -C; : > \"$t\") || exit 1\n\
         cat > \"$t\" || {{ rm -f -- \"$t\"; exit 1; }}\n\
         if command -v sha256sum >/dev/null 2>&1; then s=$(sha256sum < \"$t\"); s=${{s%% *}}\n\
         elif command -v shasum >/dev/null 2>&1; then s=$(shasum -a 256 < \"$t\"); s=${{s%% *}}\n\
         elif command -v openssl >/dev/null 2>&1; then s=$(openssl dgst -sha256 < \"$t\"); s=${{s##* }}\n\
         else rm -f -- \"$t\"; exit {no_tool}; fi\n\
         [ \"$s\" = {hash} ] || {{ rm -f -- \"$t\"; exit {mismatch}; }}\n\
         chmod 700 \"$t\" || {{ rm -f -- \"$t\"; exit 1; }}\n\
         j=$(\"$t\" --version --json 2>/dev/null </dev/null) || {{ rm -f -- \"$t\"; exit {broken}; }}\n\
         case $j in *\"\\\"version\\\":\\\"$v\\\"\"*) ;; *) rm -f -- \"$t\"; exit {broken} ;; esac\n\
         mv -f -- \"$t\" \"$d/vix\" || {{ rm -f -- \"$t\"; exit 1; }}\n\
         printf %s \"$d/vix\"\n",
        cache_dir_script(),
        hash = String::from_utf8_lossy(&sh_quote(hash.as_bytes())),
        no_tool = code::NO_HASH_TOOL,
        mismatch = code::CHECKSUM,
        broken = code::NOT_RUNNABLE,
    )
}

/// The `"version"` value of a `vix --version --json` reply.
pub(crate) fn json_version(json: &[u8]) -> Option<&str> {
    let text = std::str::from_utf8(json).ok()?;
    let (_, rest) = text.split_once("\"version\":\"")?;
    rest.split_once('"').map(|(version, _)| version)
}

/// The probe's reply: the remote platform, and each candidate's path and
/// version.
pub(crate) fn parse_probe(reply: &[u8]) -> (RemotePlatform, Vec<(PathBuf, String)>) {
    let mut fields = reply.split(|&b| b == 0);
    let mut text = || {
        String::from_utf8_lossy(fields.next().unwrap_or(&[]))
            .trim()
            .to_string()
    };
    let uname = text();
    let libc = text();
    let platform = RemotePlatform::from_probe(&uname, &libc);
    let mut candidates = Vec::new();
    while let (Some(path), Some(json)) = (fields.next(), fields.next()) {
        if let Some(v) = json_version(json) {
            candidates.push((bytes_path(path), v.to_string()));
        }
    }
    (platform, candidates)
}

/// The C library of a remote Linux host, as the find round trip saw it
/// (T801).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Libc {
    /// GNU libc: a dynamically linked glibc build runs there.
    Gnu,
    /// musl (Alpine and other musl distributions): only a static build runs.
    Musl,
    /// Not found out (or not Linux).
    Unknown,
}

/// The remote machine, from the find round trip: `uname -s`, `uname -m`
/// and, on Linux, its C library (T801).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct RemotePlatform {
    /// `uname -s`: `Linux`, `Darwin`, `FreeBSD`, …
    pub os: String,
    /// `uname -m`: `x86_64`, `aarch64`, `arm64`, …
    pub arch: String,
    /// The C library of a Linux host.
    pub libc: Libc,
}

impl RemotePlatform {
    /// The platform a `uname -sm` line and the probe's C-library word
    /// (`musl`, `gnu`, anything else unknown) describe.
    #[must_use]
    pub fn from_probe(uname: &str, libc: &str) -> Self {
        let mut words = uname.split_whitespace();
        let os = words.next().unwrap_or_default().to_string();
        let arch = words.next().unwrap_or_default().to_string();
        let libc = match libc.trim() {
            "musl" => Libc::Musl,
            "gnu" => Libc::Gnu,
            _ => Libc::Unknown,
        };
        Self { os, arch, libc }
    }

    /// `uname -sm` again, for messages.
    fn uname(&self) -> String {
        format!("{} {}", self.os, self.arch).trim().to_string()
    }
}

/// The machine this build runs on, and whether it is itself a statically
/// linked musl Linux build (which runs on any Linux of its architecture).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct LocalPlatform {
    /// `std::env::consts::OS`.
    pub os: &'static str,
    /// `std::env::consts::ARCH`.
    pub arch: &'static str,
    /// Built for a `*-linux-musl` target, which Vix links statically (T670).
    pub static_linux: bool,
}

impl LocalPlatform {
    /// This build.
    #[must_use]
    pub fn current() -> Self {
        Self::new(
            std::env::consts::OS,
            std::env::consts::ARCH,
            cfg!(all(target_os = "linux", target_env = "musl")),
        )
    }

    /// Another build (for tests and reasoning about other clients).
    #[must_use]
    pub fn new(os: &'static str, arch: &'static str, static_linux: bool) -> Self {
        Self {
            os,
            arch,
            static_linux,
        }
    }
}

/// Where an uploaded agent comes from (T801).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum AgentSource {
    /// This process's own executable (or `agent_binary`).
    OwnBinary,
    /// The statically linked musl build for this Rust target, from the local
    /// agent store.
    StaticLinux {
        /// `x86_64-unknown-linux-musl` or `aarch64-unknown-linux-musl`.
        target: &'static str,
    },
}

/// A remote `uname -m` in Rust's spelling (`amd64` is `x86_64`, `arm64`
/// is `aarch64`), or `None` for a machine Vix does not know.
fn rust_arch(machine: &str) -> Option<&'static str> {
    Some(match machine {
        "x86_64" | "amd64" => "x86_64",
        "aarch64" | "arm64" => "aarch64",
        "riscv64" => "riscv64",
        "s390x" => "s390x",
        "loongarch64" => "loongarch64",
        _ => return None,
    })
}

/// The static musl target for a remote `uname -m`, when Vix knows one.
#[must_use]
pub fn static_agent_target(machine: &str) -> Option<&'static str> {
    match rust_arch(machine)? {
        "x86_64" => Some("x86_64-unknown-linux-musl"),
        "aarch64" => Some("aarch64-unknown-linux-musl"),
        _ => None,
    }
}

/// The SHA-256 a static build for `target` must have, when this Vix was
/// built with one pinned (`VIX_AGENT_SHA256_<TARGET>` at build time). No
/// build sets them yet; see the agent spec, "Why it may be trusted".
#[must_use]
pub fn pinned_agent_sha256(target: &str) -> Option<&'static str> {
    match target {
        "x86_64-unknown-linux-musl" => option_env!("VIX_AGENT_SHA256_X86_64_UNKNOWN_LINUX_MUSL"),
        "aarch64-unknown-linux-musl" => option_env!("VIX_AGENT_SHA256_AARCH64_UNKNOWN_LINUX_MUSL"),
        _ => None,
    }
}

/// Whether `sha256` (of a store file) may be uploaded given the pinned
/// hash, if any: without a pin the store is trusted by its path; with one,
/// only an exact (case-insensitive) match passes.
fn pin_allows(pinned: Option<&str>, sha256: &str) -> bool {
    pinned.is_none_or(|p| p.trim().eq_ignore_ascii_case(sha256))
}

/// The sources to try, in order, for an agent on `remote` from a client
/// that is `local` (T801; the table in the agent spec). An empty choice is
/// an error saying why nothing can run there.
///
/// # Errors
/// No source can run on the remote machine (the message, in English).
pub fn agent_sources(
    remote: &RemotePlatform,
    local: &LocalPlatform,
) -> Result<Vec<AgentSource>, String> {
    let arch = rust_arch(&remote.arch);
    if remote.os != "Linux" {
        let uname = remote.uname();
        return if same_platform_for(&uname, local.os, local.arch) {
            Ok(vec![AgentSource::OwnBinary])
        } else {
            Err(format!(
                "the remote machine is {uname}, not {} {}",
                local.os, local.arch
            ))
        };
    }
    let same_arch = local.os == "linux" && arch == Some(local.arch);
    let own_runs = same_arch && (local.static_linux || remote.libc == Libc::Gnu);
    if own_runs {
        return Ok(vec![AgentSource::OwnBinary]);
    }
    let mut out = Vec::new();
    if let Some(target) = static_agent_target(&remote.arch) {
        out.push(AgentSource::StaticLinux { target });
    }
    if same_arch && remote.libc == Libc::Unknown {
        out.push(AgentSource::OwnBinary);
    }
    if out.is_empty() {
        return Err(format!(
            "the remote machine is {}, and there is no static Vix build for it",
            remote.uname()
        ));
    }
    Ok(out)
}

/// Whether a remote `uname -sm` matches `(local_os, local_arch)`.
fn same_platform_for(uname: &str, local_os: &str, local_arch: &str) -> bool {
    let mut words = uname.split_whitespace();
    let (Some(os), Some(arch)) = (words.next(), words.next()) else {
        return false;
    };
    let os_ok = match local_os {
        "linux" => os == "Linux",
        "macos" => os == "Darwin",
        "freebsd" => os == "FreeBSD",
        "netbsd" => os == "NetBSD",
        "openbsd" => os == "OpenBSD",
        "dragonfly" => os == "DragonFly",
        "illumos" | "solaris" => os == "SunOS",
        _ => false,
    };
    let arch_ok = match local_arch {
        "x86_64" => matches!(arch, "x86_64" | "amd64"),
        "aarch64" => matches!(arch, "aarch64" | "arm64"),
        "riscv64" => arch == "riscv64",
        "s390x" => arch == "s390x",
        "loongarch64" => arch == "loongarch64",
        _ => false,
    };
    os_ok && arch_ok
}

/// Whether a remote `uname -sm` names this machine's operating system and
/// architecture, so this binary can run there. Unknown pairs never match.
#[must_use]
pub fn same_platform(uname: &str) -> bool {
    same_platform_for(uname, std::env::consts::OS, std::env::consts::ARCH)
}

/// The local agent store for this version: `<data dir>/vix/agents/<version>`
/// (T801), or `None` without a home directory.
#[must_use]
pub fn default_static_agents() -> Option<PathBuf> {
    vix_fileops::user_dirs::data_dir("vix").map(|d| d.join("agents").join(VERSION))
}

/// SHA-256 of `bytes`, in lowercase hex.
pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest as _, Sha256};
    use std::fmt::Write as _;
    Sha256::digest(bytes)
        .iter()
        .fold(String::with_capacity(64), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
}

impl<T: Transport> ShellAuthority<T> {
    /// Find, upload (as the options allow) and start the remote agent, and
    /// route file operations through it from now on. Never fails: when no
    /// agent can run, the shell scripts stay in use, and the returned (and
    /// [`ShellAuthority::agent_status`]) status says why.
    pub fn start_agent(&self) -> AgentStatus {
        let status = self.try_start_agent();
        self.set_agent_status(status.clone());
        status
    }

    /// The fallible body of [`ShellAuthority::start_agent`]: every failure
    /// is folded into an [`AgentStatus`] rather than returned, because a
    /// missing agent is never fatal.
    fn try_start_agent(&self) -> AgentStatus {
        let mode = self.transport().agent_mode();
        if mode == AgentMode::Off {
            return AgentStatus::Off;
        }
        let reply = match self.run_script(probe_script().as_bytes(), None) {
            Ok(r) => r,
            Err(e) => return AgentStatus::Unavailable(e.to_string()),
        };
        let (platform, candidates) = parse_probe(&reply);
        let mut why = None;
        for (path, version) in candidates {
            if version != VERSION {
                why = Some(format!(
                    "{} is Vix {version}, not {VERSION}",
                    path.display()
                ));
                continue;
            }
            match self.launch_agent(&path) {
                Ok(()) => {
                    return AgentStatus::Running {
                        path,
                        uploaded: false,
                    };
                }
                Err(e) => why = Some(e.to_string()),
            }
        }
        if mode != AgentMode::Upload {
            return why.map_or(AgentStatus::NotInstalled, AgentStatus::Unavailable);
        }
        let sources = match agent_sources(&platform, &LocalPlatform::current()) {
            Ok(s) => s,
            Err(why) => return AgentStatus::Unavailable(why),
        };
        let mut reasons = Vec::new();
        for source in sources {
            let uploaded = self
                .agent_bytes(source)
                .and_then(|bytes| self.upload_agent(&bytes, &sha256_hex(&bytes)))
                .and_then(|path| self.launch_agent(&path).map(|()| path));
            match uploaded {
                Ok(path) => {
                    return AgentStatus::Running {
                        path,
                        uploaded: true,
                    };
                }
                Err(e) => reasons.push(e.to_string()),
            }
        }
        AgentStatus::Unavailable(reasons.join("; "))
    }

    /// The bytes to upload from `source` (T801).
    fn agent_bytes(&self, source: AgentSource) -> io::Result<Vec<u8>> {
        match source {
            AgentSource::OwnBinary => self.local_agent_binary(),
            AgentSource::StaticLinux { target } => self.static_agent_binary(target),
        }
    }

    /// The static build for `target` from the local agent store
    /// (`<store>/<target>/vix`), refused when this build pins another hash
    /// for it.
    fn static_agent_binary(&self, target: &str) -> io::Result<Vec<u8>> {
        let store = self
            .transport()
            .static_agents()
            .map(Path::to_path_buf)
            .or_else(default_static_agents)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no local agent store"))?;
        let path = store.join(target).join("vix");
        let bytes = std::fs::read(&path).map_err(|e| {
            io::Error::new(
                e.kind(),
                format!(
                    "the remote machine needs the static {target} build of Vix {VERSION} at {}: {e}",
                    path.display()
                ),
            )
        })?;
        if !pin_allows(pinned_agent_sha256(target), &sha256_hex(&bytes)) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "{} does not have the SHA-256 this Vix pins for {target}",
                    path.display()
                ),
            ));
        }
        Ok(bytes)
    }

    /// The bytes of the binary to upload: the transport's agent binary
    /// ([`super::SshOptions::agent_binary`]),
    /// else this process's executable when it is a `vix` (a GUI front end
    /// or a test harness is not an agent).
    fn local_agent_binary(&self) -> io::Result<Vec<u8>> {
        let path = if let Some(p) = self.transport().agent_binary() {
            p.to_path_buf()
        } else {
            let exe = std::env::current_exe()?;
            if exe.file_stem().and_then(|s| s.to_str()) != Some("vix") {
                return Err(io::Error::new(
                    io::ErrorKind::Unsupported,
                    "this program is not the vix binary, so it cannot be uploaded as the agent",
                ));
            }
            exe
        };
        std::fs::read(path)
    }

    /// Upload `binary` as this version's remote agent and return its remote
    /// path. `sha256` (lowercase hex) is the hash the remote side must
    /// compute for what it received; on a mismatch, or when the result does
    /// not run and report this version, the temporary file is removed and
    /// nothing is installed.
    ///
    /// # Errors
    /// `InvalidData` for a checksum mismatch, `Unsupported` when the remote
    /// machine has no `sha256sum`, `shasum` or `openssl`, or the binary does
    /// not run there; `PermissionDenied` when the cache directory is not
    /// this user's; or the transfer's error.
    pub fn upload_agent(&self, binary: &[u8], sha256: &str) -> io::Result<PathBuf> {
        if sha256.len() != 64 || !sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "not a SHA-256 hash",
            ));
        }
        let token = format!(".vix-upload-{}", self.save_token());
        let script = upload_script(&sha256.to_ascii_lowercase(), &token);
        let out = self.run_script(script.as_bytes(), Some(binary))?;
        if out.is_empty() {
            return Err(io::Error::other("the upload printed no path"));
        }
        Ok(bytes_path(&out))
    }

    /// Start `path --remote-agent` over the transport (`ssh`, `docker exec`,
    /// …) and complete the handshake.
    fn launch_agent(&self, path: &Path) -> io::Result<()> {
        let mut script = b"exec ".to_vec();
        script.extend(sh_quote(&path_bytes(path)));
        script.extend_from_slice(b" --remote-agent\n");
        let cmd: Command = self.script_command(&script);
        let client = AgentClient::spawn(cmd)?;
        self.set_agent(Some(client));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_setting_names_a_mode() {
        assert_eq!(AgentMode::from_setting("off"), AgentMode::Off);
        assert_eq!(AgentMode::from_setting(" Upload "), AgentMode::Upload);
        assert_eq!(AgentMode::from_setting("installed"), AgentMode::Installed);
        assert_eq!(AgentMode::from_setting("bogus"), AgentMode::Installed);
    }

    #[test]
    fn probe_replies_parse() {
        let reply = b"Linux x86_64\0musl\0/home/me/.cache/vix/agent/1.0.0/vix\0{\"name\":\"vix\",\"version\":\"1.0.0\",\"capabilities\":[]}\0/usr/bin/vix\0junk\0";
        let (platform, c) = parse_probe(reply);
        assert_eq!(platform, RemotePlatform::from_probe("Linux x86_64", "musl"));
        assert_eq!(platform.libc, Libc::Musl);
        assert_eq!(platform.uname(), "Linux x86_64");
        assert_eq!(
            c,
            [(
                PathBuf::from("/home/me/.cache/vix/agent/1.0.0/vix"),
                "1.0.0".to_string()
            )]
        );
        assert_eq!(parse_probe(b"").1, []);
        assert_eq!(json_version(b"{\"version\":\"2"), None);
    }

    #[test]
    fn platforms_match_only_this_one() {
        assert!(!same_platform(""));
        assert!(!same_platform("Plan9 mips"));
        let os = [("linux", "Linux"), ("macos", "Darwin")]
            .into_iter()
            .find_map(|(k, v)| (k == std::env::consts::OS).then_some(v));
        let arch = [("x86_64", "x86_64"), ("aarch64", "arm64")]
            .into_iter()
            .find_map(|(k, v)| (k == std::env::consts::ARCH).then_some(v));
        if let (Some(os), Some(arch)) = (os, arch) {
            assert!(same_platform(&format!("{os} {arch}")));
            assert!(!same_platform(&format!("{os} sparc64")));
        }
        for (uname, los, larch, want) in [
            ("Linux x86_64", "linux", "x86_64", true),
            ("Linux amd64", "linux", "x86_64", true),
            ("Darwin arm64", "macos", "aarch64", true),
            ("FreeBSD riscv64", "freebsd", "riscv64", true),
            ("NetBSD s390x", "netbsd", "s390x", true),
            ("OpenBSD loongarch64", "openbsd", "loongarch64", true),
            ("DragonFly x86_64", "dragonfly", "x86_64", true),
            ("SunOS x86_64", "illumos", "x86_64", true),
            ("SunOS x86_64", "solaris", "x86_64", true),
            ("Linux x86_64", "haiku", "x86_64", false),
            ("Linux mips", "linux", "mips", false),
        ] {
            assert_eq!(same_platform_for(uname, los, larch), want, "{uname}");
        }
    }

    #[test]
    fn the_libc_word_parses() {
        let p = RemotePlatform::from_probe("Linux aarch64", "gnu\n");
        assert_eq!(
            (p.os.as_str(), p.arch.as_str(), p.libc),
            ("Linux", "aarch64", Libc::Gnu)
        );
        assert_eq!(
            RemotePlatform::from_probe("Darwin arm64", "").libc,
            Libc::Unknown
        );
        assert_eq!(RemotePlatform::from_probe("", "bogus").uname(), "");
        let (empty, none) = parse_probe(b"");
        assert_eq!(empty.os, "");
        assert_eq!(none.len(), 0);
    }

    /// Every row of the agent spec's "Which binary is sent" table.
    #[test]
    fn the_sources_follow_the_spec_table() {
        use AgentSource::{OwnBinary as Own, StaticLinux};
        const X86: AgentSource = StaticLinux {
            target: "x86_64-unknown-linux-musl",
        };
        const ARM: AgentSource = StaticLinux {
            target: "aarch64-unknown-linux-musl",
        };
        let glibc = LocalPlatform::new("linux", "x86_64", false);
        let musl = LocalPlatform::new("linux", "x86_64", true);
        let mac = LocalPlatform::new("macos", "aarch64", false);
        let windows = LocalPlatform::new("windows", "x86_64", false);
        let r = |uname: &str, libc: &str| RemotePlatform::from_probe(uname, libc);
        for (remote, local, want) in [
            // Not Linux: only the same system and architecture.
            (r("Darwin arm64", ""), mac, Some(vec![Own])),
            (
                r("FreeBSD amd64", ""),
                LocalPlatform::new("freebsd", "x86_64", false),
                Some(vec![Own]),
            ),
            (r("Darwin x86_64", ""), mac, None),
            (r("FreeBSD amd64", ""), glibc, None),
            // Linux, same architecture.
            (r("Linux x86_64", "musl"), musl, Some(vec![Own])),
            (r("Linux x86_64", "gnu"), musl, Some(vec![Own])),
            (r("Linux x86_64", ""), musl, Some(vec![Own])),
            (r("Linux x86_64", "gnu"), glibc, Some(vec![Own])),
            (r("Linux amd64", "gnu"), glibc, Some(vec![Own])),
            (r("Linux x86_64", "musl"), glibc, Some(vec![X86])),
            (r("Linux x86_64", ""), glibc, Some(vec![X86, Own])),
            // Linux, another architecture or another client system.
            (r("Linux aarch64", "gnu"), glibc, Some(vec![ARM])),
            (r("Linux arm64", "musl"), musl, Some(vec![ARM])),
            (r("Linux x86_64", "gnu"), mac, Some(vec![X86])),
            (r("Linux x86_64", "musl"), mac, Some(vec![X86])),
            (r("Linux aarch64", ""), mac, Some(vec![ARM])),
            (r("Linux x86_64", "musl"), windows, Some(vec![X86])),
            // No musl target for these.
            (r("Linux riscv64", "musl"), glibc, None),
            (r("Linux mips", "gnu"), glibc, None),
            (r("", ""), glibc, None),
        ] {
            let got = agent_sources(&remote, &local);
            match want {
                Some(want) => assert_eq!(got, Ok(want), "{remote:?} from {local:?}"),
                None => assert!(got.is_err(), "{remote:?} from {local:?}: {got:?}"),
            }
        }
        let why = agent_sources(&r("Linux riscv64", "musl"), &glibc).unwrap_err();
        assert!(why.contains("Linux riscv64"), "{why}");
        assert_eq!(LocalPlatform::current().arch, std::env::consts::ARCH);
    }

    #[test]
    fn a_pinned_hash_must_match() {
        let h = sha256_hex(b"agent");
        assert!(pin_allows(None, &h), "no pin: the store is trusted by path");
        assert!(pin_allows(Some(&h.to_ascii_uppercase()), &h));
        assert!(!pin_allows(Some(&sha256_hex(b"other")), &h));
        assert_eq!(
            static_agent_target("amd64"),
            Some("x86_64-unknown-linux-musl")
        );
        assert_eq!(static_agent_target("s390x"), None);
        assert_eq!(pinned_agent_sha256("riscv64gc-unknown-linux-musl"), None);
    }

    #[test]
    fn the_default_store_is_versioned() {
        if let Some(store) = default_static_agents() {
            assert!(store.ends_with(Path::new("agents").join(VERSION)));
        }
    }

    #[test]
    fn hashes_are_lowercase_hex() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
