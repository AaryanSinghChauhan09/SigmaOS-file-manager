#![forbid(unsafe_code)]
//! SigmaOS-file-manager — file registry CLI.
//!
//! Registry state: $XDG_DATA_HOME/sigmaos/fm.json (or --state PATH).
//! Component config:  $XDG_CONFIG_HOME/sigmaos/file-manager.json (or --config PATH).
//!
//!   config show|save [--debug] [--log-level L]
//!   init | start | stop | status
//!   scan <dir>            index a directory into the registry
//!   files list [--type regular|directory|symlink|...] | files get <path>
//!   files remove <path>   files stats

use file_manager::sigmafilemanager::{FileType, SigmaFileManager};
use file_manager::{Component, Config, FileManager};
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

macro_rules! p {
    ($($a:tt)*) => { let _ = writeln!(std::io::stdout().lock(), $($a)*); };
}
macro_rules! ep {
    ($($a:tt)*) => { let _ = writeln!(std::io::stderr().lock(), $($a)*); };
}

fn xdg_data() -> PathBuf {
    std::env::var("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".local/share")
        })
}

fn default_state() -> PathBuf {
    xdg_data().join("sigmaos/fm.json")
}
fn default_config() -> PathBuf {
    std::env::var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".config")
        })
        .join("sigmaos/file-manager.json")
}

fn file_type_from(s: &str) -> Option<FileType> {
    Some(match s {
        "regular" | "file" => FileType::Regular,
        "directory" | "dir" => FileType::Directory,
        "symlink" => FileType::Symlink,
        "chardev" | "char" => FileType::CharacterDevice,
        "blockdev" | "block" => FileType::BlockDevice,
        "socket" => FileType::Socket,
        "fifo" => FileType::FIFO,
        _ => return None,
    })
}

fn type_name(t: FileType) -> &'static str {
    match t {
        FileType::Regular => "regular",
        FileType::Directory => "directory",
        FileType::Symlink => "symlink",
        FileType::CharacterDevice => "chardev",
        FileType::BlockDevice => "blockdev",
        FileType::Socket => "socket",
        FileType::FIFO => "fifo",
        FileType::Unknown => "unknown",
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut state = default_state();
    let mut cfg_path = default_config();
    let mut rest = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--state" if i + 1 < args.len() => {
                state = PathBuf::from(&args[i + 1]);
                i += 2;
            }
            "--config" if i + 1 < args.len() => {
                cfg_path = PathBuf::from(&args[i + 1]);
                i += 2;
            }
            a => {
                rest.push(a.to_string());
                i += 1;
            }
        }
    }
    if rest.is_empty() {
        ep!("usage: file-manager [--state P] [--config P] config|init|start|stop|status|scan|files ...");
        return ExitCode::from(2);
    }
    let fail = |e: String| {
        ep!("error: {e}");
        ExitCode::FAILURE
    };
    let load_fm = || -> SigmaFileManager {
        std::fs::read_to_string(&state)
            .ok()
            .and_then(|_| SigmaFileManager::load_from(&state).ok())
            .unwrap_or_default()
    };
    let save_fm = |fm: &SigmaFileManager| -> Result<(), String> {
        if let Some(p) = state.parent() {
            std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        fm.save_to(&state).map_err(|e| e.to_string())
    };
    let code = match rest[0].as_str() {
        "config" => {
            let mut cfg = std::fs::read_to_string(&cfg_path)
                .ok()
                .and_then(|d| serde_json::from_str::<Config>(&d).ok())
                .unwrap_or_default();
            match rest.get(1).map(String::as_str) {
                Some("save") => {
                    for f in &rest[2..] {
                        match f.as_str() {
                            "--debug" => cfg.debug = true,
                            "--no-debug" => cfg.debug = false,
                            _ => {}
                        }
                    }
                    if let Some(p) = cfg_path.parent() {
                        let _ = std::fs::create_dir_all(p);
                    }
                    match serde_json::to_string_pretty(&cfg) {
                        Ok(d) => match std::fs::write(&cfg_path, d) {
                            Ok(()) => {
                                p!("saved {}", cfg_path.display());
                                ExitCode::SUCCESS
                            }
                            Err(e) => fail(e.to_string()),
                        },
                        Err(e) => fail(e.to_string()),
                    }
                }
                _ => {
                    p!(
                        "enabled={} debug={} log_level={}",
                        cfg.enabled,
                        cfg.debug,
                        cfg.log_level
                    );
                    p!("config: {}", cfg_path.display());
                    ExitCode::SUCCESS
                }
            }
        }
        "init" | "start" | "stop" | "status" => {
            let cfg = std::fs::read_to_string(&cfg_path)
                .ok()
                .and_then(|d| serde_json::from_str::<Config>(&d).ok())
                .unwrap_or_default();
            let mut fm = FileManager::new(cfg);
            let r = match rest[0].as_str() {
                "init" => fm.initialize(),
                "start" => fm.start(),
                "stop" => fm.stop(),
                _ => Ok(()),
            };
            match r {
                Ok(()) => {
                    p!("{} -> {:?}", fm.name(), fm.status());
                    ExitCode::SUCCESS
                }
                Err(e) => fail(e.to_string()),
            }
        }
        "scan" => {
            let Some(dir) = rest.get(1) else {
                return ExitCode::from(2);
            };
            let mut fm = load_fm();
            match fm.scan_dir(std::path::Path::new(dir)) {
                Ok(n) => match save_fm(&fm) {
                    Ok(()) => {
                        p!("indexed {n} entries from {dir} (total {})", fm.file_count());
                        ExitCode::SUCCESS
                    }
                    Err(e) => fail(e),
                },
                Err(e) => fail(format!("scan {dir}: {e}")),
            }
        }
        "files" => match rest.get(1).map(String::as_str) {
            Some("list") => {
                let fm = load_fm();
                let mut ty = None;
                let mut j = 2;
                while j < rest.len() {
                    if rest[j] == "--type" {
                        ty = rest.get(j + 1).and_then(|s| file_type_from(s));
                        j += 2;
                    } else {
                        j += 1;
                    }
                }
                let entries: Vec<_> = match ty {
                    Some(t) => fm.list_files_by_type(t),
                    None => fm.list_files(),
                };
                for e in entries {
                    p!(
                        "{:<10} {:>10} {:>6} {:<6} {}",
                        type_name(e.file_type),
                        e.size,
                        format!("{:o}", e.permissions.mode()),
                        e.owner,
                        e.path
                    );
                }
                p!(
                    "-- {} file(s), {} bytes total",
                    fm.file_count(),
                    fm.total_size()
                );
                ExitCode::SUCCESS
            }
            Some("get") => {
                let Some(p) = rest.get(2) else {
                    return ExitCode::from(2);
                };
                let fm = load_fm();
                match fm.get_file(p) {
                    Some(e) => {
                        p!(
                            "path={} type={} size={} mode={:o} owner={} group={}",
                            e.path,
                            type_name(e.file_type),
                            e.size,
                            e.permissions.mode(),
                            e.owner,
                            e.group
                        );
                        ExitCode::SUCCESS
                    }
                    None => fail(format!("'{p}' not in registry")),
                }
            }
            Some("remove") => {
                let Some(p) = rest.get(2) else {
                    return ExitCode::from(2);
                };
                let mut fm = load_fm();
                if fm.remove_file(p) {
                    match save_fm(&fm) {
                        Ok(()) => {
                            p!("removed {p}");
                            ExitCode::SUCCESS
                        }
                        Err(e) => fail(e),
                    }
                } else {
                    fail(format!("'{p}' not in registry"))
                }
            }
            Some("stats") => {
                let fm = load_fm();
                let mut counts: std::collections::BTreeMap<&str, usize> = Default::default();
                for e in fm.list_files() {
                    *counts.entry(type_name(e.file_type)).or_default() += 1;
                }
                p!("files={} total_bytes={}", fm.file_count(), fm.total_size());
                for (t, n) in counts {
                    p!("  {t}: {n}");
                }
                ExitCode::SUCCESS
            }
            _ => ExitCode::from(2),
        },
        _ => {
            ep!("unknown command: {}", rest[0]);
            ExitCode::from(2)
        }
    };
    code
}
