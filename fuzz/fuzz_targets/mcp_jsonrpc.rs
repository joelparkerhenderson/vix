#![no_main]

use libfuzzer_sys::fuzz_target;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

struct NoopHost;

impl vix_mcp_server::Host for NoopHost {
    fn open_buffers(&self, _root: &Path) -> Vec<PathBuf> {
        Vec::new()
    }

    fn sqlite_schema(
        &self,
        _path: &Path,
    ) -> Option<Result<Vec<vix_mcp_server::Table>, vix_mcp_server::HostError>> {
        None
    }
}

fn empty_root() -> &'static PathBuf {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    ROOT.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!("vix-fuzz-mcp-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        dir
    })
}

fuzz_target!(|data: &[u8]| {
    if let Ok(s) = std::str::from_utf8(data)
        && let Some(path) = vix_mcp_server::uri_path(s)
        && path.starts_with('/')
        && !path.contains('\0')
    {
        // A path read from a URI prints back to a URI naming the same path.
        let uri = vix_mcp_server::file_uri(Path::new(&path));
        assert_eq!(
            vix_mcp_server::uri_path(&uri).as_deref(),
            Some(path.as_str()),
            "{uri}"
        );
    }
    if let Ok(mut server) = vix_mcp_server::Server::new(empty_root(), NoopHost, "0.0.0") {
        let mut out = Vec::new();
        let _ = vix_mcp_server::serve(&mut server, Cursor::new(data), &mut out);
        // At most one reply per input line, each one JSON-RPC 2.0 object on a
        // line of its own.
        let lines = data
            .split(|&b| b == b'\n')
            .filter(|l| !l.is_empty())
            .count();
        let replies = String::from_utf8(out).expect("replies are UTF-8");
        assert!(replies.is_empty() || replies.ends_with('\n'));
        let mut n = 0;
        for reply in replies.lines() {
            n += 1;
            let v: serde_json::Value = serde_json::from_str(reply).expect("reply is JSON");
            assert_eq!(v["jsonrpc"], "2.0", "{reply}");
            assert!(v.get("id").is_some(), "{reply}");
            assert!(
                v.get("result").is_some() != v.get("error").is_some(),
                "{reply}"
            );
        }
        assert!(n <= lines, "{n} replies to {lines} lines");
    }
});
