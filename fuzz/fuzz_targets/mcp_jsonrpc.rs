#![no_main]

use libfuzzer_sys::fuzz_target;
use std::io::{self, Cursor};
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
    if let Ok(s) = std::str::from_utf8(data) {
        let _ = vix_mcp_server::uri_path(s);
    }
    if let Ok(mut server) = vix_mcp_server::Server::new(empty_root(), NoopHost, "0.0.0") {
        let _ = vix_mcp_server::serve(&mut server, Cursor::new(data), io::sink());
    }
});
