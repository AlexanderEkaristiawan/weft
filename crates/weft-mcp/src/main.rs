//! `weft-mcp` binary entrypoint: runs the Weft MCP server over stdio.

use std::io::{self, BufReader};
use std::path::PathBuf;

use weft_core::{FsLocalStore, WeftService};
use weft_mcp::McpServer;

fn main() {
    let data_dir = match resolve_data_dir() {
        Ok(dir) => dir,
        Err(msg) => {
            eprintln!("weft-mcp: {msg}");
            std::process::exit(1);
        }
    };

    let store = match FsLocalStore::new(&data_dir) {
        Ok(store) => store,
        Err(err) => {
            eprintln!("weft-mcp: failed to open Weft store at {}: {err}", data_dir.display());
            std::process::exit(1);
        }
    };
    let service = match WeftService::new(store) {
        Ok(svc) => svc,
        Err(err) => {
            eprintln!("weft-mcp: failed to open Weft store at {}: {err}", data_dir.display());
            std::process::exit(1);
        }
    };

    let mut server = McpServer::new(service);
    let stdin = io::stdin();
    let stdout = io::stdout();
    if let Err(err) = server.run_stdio(BufReader::new(stdin.lock()), stdout.lock()) {
        eprintln!("weft-mcp: stdio error: {err}");
        std::process::exit(1);
    }
}

fn resolve_data_dir() -> Result<PathBuf, String> {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--data-dir" {
            let val = args
                .next()
                .ok_or_else(|| "--data-dir requires a path argument".to_string())?;
            return Ok(PathBuf::from(val));
        }
    }
    if let Ok(env_dir) = std::env::var("WEFT_DATA_DIR") {
        if !env_dir.trim().is_empty() {
            return Ok(PathBuf::from(env_dir));
        }
    }
    default_data_dir()
}

fn default_data_dir() -> Result<PathBuf, String> {
    #[cfg(target_os = "windows")]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            return Ok(PathBuf::from(appdata).join("Weft"));
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME") {
            return Ok(PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("Weft"));
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
            return Ok(PathBuf::from(xdg).join("weft"));
        }
        if let Ok(home) = std::env::var("HOME") {
            return Ok(PathBuf::from(home).join(".local").join("share").join("weft"));
        }
    }
    Err("Could not determine Weft data directory; pass --data-dir <path> or set WEFT_DATA_DIR".to_string())
}
