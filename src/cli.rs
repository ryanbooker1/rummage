use std::collections::{HashMap, HashSet};
use std::sync::{Arc, RwLock};

use tokio::sync::mpsc;

use crate::app::{IndexedFile, NameSearchMsg, SearchTarget};
use crate::config::Config;
use crate::search;

pub struct Cli {
    pub query: Option<String>,
    pub target: Option<String>,
    pub mode: Option<String>,
    pub content_search: bool,
    pub case_sensitive: bool,
    pub fuzzy: bool,
    pub location: Option<String>,
    pub limit: usize,
    pub null: bool,
}

impl Cli {
    pub fn parse() -> Self {
        use lexopt::prelude::*;
        let mut cli = Cli {
            query: None, target: None, mode: None,
            content_search: false, case_sensitive: false,
            fuzzy: false, location: None, limit: 0, null: false,
        };
        let mut parser = lexopt::Parser::from_env();
        loop {
            match parser.next() {
                Err(e) => { eprintln!("rum: {e}"); std::process::exit(1); }
                Ok(None) => break,
                Ok(Some(arg)) => match arg {
                    Short('t') | Long("search-target") => {
                        cli.target = parser.value().ok().and_then(|v| v.string().ok());
                    }
                    Short('s') | Long("search-mode") => {
                        cli.mode = parser.value().ok().and_then(|v| v.string().ok());
                    }
                    Short('f') | Long("search-file-content") => cli.content_search = true,
                    Short('a') | Long("case-sensitive")       => cli.case_sensitive = true,
                    Short('z') | Long("fuzzy")                => cli.fuzzy = true,
                    Short('0') | Long("null")                 => cli.null = true,
                    Short('l') | Long("location") => {
                        cli.location = parser.value().ok().and_then(|v| v.string().ok());
                    }
                    Short('n') | Long("limit") => {
                        cli.limit = parser.value().ok()
                            .and_then(|v| v.parse().ok())
                            .unwrap_or(0);
                    }
                    Short('h') | Long("help") => { print_help(); std::process::exit(0); }
                    Short('V') | Long("version") => {
                        println!("rum {}", env!("CARGO_PKG_VERSION"));
                        std::process::exit(0);
                    }
                    Value(val) if cli.query.is_none() => {
                        cli.query = val.string().ok();
                    }
                    arg => { eprintln!("rum: unexpected argument: {arg:?}"); std::process::exit(1); }
                }
            }
        }
        cli
    }
}

fn print_help() {
    println!("rum {} — fuzzy file finder with SSH support", env!("CARGO_PKG_VERSION"));
    println!();
    println!("USAGE: rum [OPTIONS] [QUERY]");
    println!();
    println!("Run without arguments to open the interactive TUI.");
    println!("Provide QUERY to search non-interactively and print matching paths to stdout.");
    println!();
    println!("OPTIONS:");
    println!("  -t, --search-target <TARGET>  What to search: files, dirs, all, content");
    println!("  -s, --search-mode <MODE>       Search mode: index, live, both");
    println!("  -f, --search-file-content      Search inside file contents");
    println!("  -a, --case-sensitive           Case-sensitive matching");
    println!("  -z, --fuzzy                    Fuzzy matching (non-adjacent letters)");
    println!("  -l, --location <LOCATION>      Restrict to a location by name or ID");
    println!("  -n, --limit <N>                Max results (0 = unlimited)");
    println!("  -0, --null                     Separate output with NUL bytes (for xargs -0)");
    println!("  -h, --help                     Print help");
    println!("  -V, --version                  Print version");
}

pub async fn run_cli(
    cli: &Cli,
    config: &Config,
    credentials: HashMap<String, String>,
    file_index: Arc<RwLock<Vec<IndexedFile>>>,
) {
    let query = match &cli.query {
        Some(q) if !q.is_empty() => q.clone(),
        _ => return,
    };

    if query.len() < 2 {
        eprintln!("rum: query must be at least 2 characters");
        std::process::exit(1);
    }

    // Resolve each option: CLI flag takes priority, then saved config settings.
    let target_str = cli.target.as_deref().unwrap_or(&config.settings.search_target).to_string();
    let mode_str   = cli.mode.as_deref().unwrap_or(&config.settings.search_mode).to_string();
    let use_content        = cli.content_search || config.settings.content_search;
    let use_case_sensitive = cli.case_sensitive || config.settings.case_sensitive_search;
    // --fuzzy turns fuzzy ON (consecutive OFF); without the flag, use the saved setting.
    let use_consecutive = if cli.fuzzy { false } else { config.settings.consecutive_search };
    // 0 = unlimited; use a sentinel that won't overflow when doubled in comparisons.
    let limit = if cli.limit == 0 { usize::MAX / 2 } else { cli.limit };

    let target = match target_str.as_str() {
        "dirs"    => SearchTarget::Folders,
        "all"     => SearchTarget::Both,
        "content" => SearchTarget::Content,
        _         => SearchTarget::Files,
    };

    // Resolve location filter: match by name or ID (case-insensitive name).
    let loc_filter: Option<String> = cli.location.as_ref().and_then(|name| {
        config.locations.iter()
            .find(|l| l.id == *name || l.name.eq_ignore_ascii_case(name))
            .map(|l| l.id.clone())
    });

    if let Some(ref wanted) = cli.location {
        if loc_filter.is_none() {
            eprintln!("rum: location {:?} not found", wanted);
            std::process::exit(1);
        }
    }

    let show_location = config.locations.iter().filter(|l| l.enabled).count() > 1;
    let sep: &str = if cli.null { "\0" } else { "\n" };

    // ── Name search ─────────────────────────────────────────────────────────
    if target != SearchTarget::Content {
        let results = run_name_search(
            &query, config, &credentials, &file_index,
            target, use_consecutive, use_case_sensitive,
            &loc_filter, limit, &mode_str,
        ).await;

        for r in &results {
            if show_location {
                let loc_name = config.locations.iter()
                    .find(|l| l.id == r.file.location_id)
                    .map(|l| l.name.as_str())
                    .unwrap_or("?");
                print!("{}:{}{}", loc_name, r.file.path, sep);
            } else {
                print!("{}{}", r.file.path, sep);
            }
        }
    }

    // ── Content search ───────────────────────────────────────────────────────
    if use_content || target == SearchTarget::Content {
        run_content_search(
            &query, config, &credentials,
            use_case_sensitive, &loc_filter, limit, sep,
        ).await;
    }
}

async fn run_name_search(
    query: &str,
    config: &Config,
    credentials: &HashMap<String, String>,
    file_index: &Arc<RwLock<Vec<IndexedFile>>>,
    target: SearchTarget,
    consecutive: bool,
    case_sensitive: bool,
    loc_filter: &Option<String>,
    limit: usize,
    mode_str: &str,
) -> Vec<crate::app::SearchResult> {
    use crate::app::SearchMode;

    let mode = match mode_str {
        "index" => SearchMode::Index,
        "live"  => SearchMode::Live,
        _       => SearchMode::Both,
    };

    let (tx, mut rx) = mpsc::channel::<NameSearchMsg>(512);
    // Cancel senders kept alive so tasks don't see a disconnected receiver.
    let mut _cancel_txs: Vec<mpsc::Sender<()>> = Vec::new();
    let mut pending: usize = 0;

    // Indexed phase
    let index_empty = file_index.read().map(|i| i.is_empty()).unwrap_or(true);
    if matches!(mode, SearchMode::Index | SearchMode::Both) && !index_empty {
        let (cancel_tx, cancel_rx) = mpsc::channel::<()>(1);
        _cancel_txs.push(cancel_tx);
        pending += 1;
        search::search_names_indexed_async(
            query.to_string(), file_index.clone(), loc_filter.clone(),
            std::collections::HashMap::new(),
            target, consecutive, case_sensitive, tx.clone(), cancel_rx,
        );
    }

    // Live phase
    if matches!(mode, SearchMode::Live | SearchMode::Both) {
        for loc in config.locations.iter().filter(|l| l.enabled && l.kind == "local") {
            if loc_filter.as_ref().map_or(false, |id| id != &loc.id) { continue; }
            let (cancel_tx, cancel_rx) = mpsc::channel::<()>(1);
            _cancel_txs.push(cancel_tx);
            pending += 1;
            search::search_names_live_async(
                query.to_string(), vec![loc.clone()], target,
                consecutive, case_sensitive, tx.clone(), cancel_rx,
            );
        }
        for loc in config.locations.iter().filter(|l| l.enabled && l.kind == "ssh") {
            if loc_filter.as_ref().map_or(false, |id| id != &loc.id) { continue; }
            let (cancel_tx, cancel_rx) = mpsc::channel::<()>(1);
            _cancel_txs.push(cancel_tx);
            pending += 1;
            search::search_names_ssh_async(
                query.to_string(), loc.clone(), credentials.clone(),
                target, consecutive, case_sensitive, tx.clone(), cancel_rx,
            );
        }
    }

    drop(tx); // close our sender so channel drains when all tasks finish

    let mut results: Vec<crate::app::SearchResult> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    use std::io::IsTerminal;
    let stderr_tty = std::io::stderr().is_terminal();
    let mut progress_shown = false;

    while pending > 0 {
        match rx.recv().await {
            Some(NameSearchMsg::Batch(batch)) => {
                for r in batch {
                    let key = format!("{}:{}", r.file.location_id, r.file.path);
                    if seen.insert(key) {
                        results.push(r);
                    }
                }
                if results.len() >= limit * 2 { break; }
            }
            Some(NameSearchMsg::Done { .. }) => {
                pending = pending.saturating_sub(1);
            }
            Some(NameSearchMsg::Error(e)) => {
                if progress_shown { eprint!("\r\x1b[K"); }
                eprintln!("rum: {}", e);
                progress_shown = false;
                pending = pending.saturating_sub(1);
            }
            Some(NameSearchMsg::Searching { count, current_dir, .. }) => {
                if stderr_tty {
                    use std::io::Write;
                    if count > 0 {
                        eprint!("\r\x1b[K  scanning: {} ({} found)", current_dir, count);
                    } else {
                        eprint!("\r\x1b[K  scanning: {}", current_dir);
                    }
                    let _ = std::io::stderr().flush();
                    progress_shown = true;
                }
            }
            Some(NameSearchMsg::IndexProgress { processed, total }) => {
                if stderr_tty {
                    use std::io::Write;
                    if total > 0 {
                        let pct = processed * 100 / total;
                        eprint!("\r\x1b[K  searching index: {}/{} ({}%)", processed, total, pct);
                    } else {
                        eprint!("\r\x1b[K  searching index…");
                    }
                    let _ = std::io::stderr().flush();
                    progress_shown = true;
                }
            }
            None => break,
        }
    }

    // Clear the progress line before printing results.
    if progress_shown {
        use std::io::Write;
        eprint!("\r\x1b[K");
        let _ = std::io::stderr().flush();
    }

    // Sort by score descending and truncate.
    results.sort_by(|a, b| b.score.cmp(&a.score));
    results.truncate(limit);
    results
}

async fn run_content_search(
    query: &str,
    config: &Config,
    credentials: &HashMap<String, String>,
    case_sensitive: bool,
    loc_filter: &Option<String>,
    limit: usize,
    sep: &str,
) {
    use crate::ssh_client::SshClient;

    let mut printed = 0usize;

    for loc in config.locations.iter().filter(|l| l.enabled) {
        if loc_filter.as_ref().map_or(false, |id| id != &loc.id) { continue; }
        if printed >= limit { break; }

        if loc.kind == "local" {
            use std::io::{IsTerminal, Write};
            let stderr_tty = std::io::stderr().is_terminal();
            let query_lower = query.to_lowercase();
            let walker = walkdir::WalkDir::new(&loc.path)
                .follow_links(false)
                .into_iter()
                .filter_entry(|e| e.depth() == 0 || !e.file_name().to_string_lossy().starts_with('.'));
            for entry in walker.flatten() {
                if printed >= limit { break; }
                let path = entry.path();
                if !path.is_file() { continue; }
                let path_str = path.to_string_lossy().into_owned();
                if stderr_tty {
                    eprint!("\r\x1b[K  {}", path_str);
                    let _ = std::io::stderr().flush();
                }
                let Ok(content) = std::fs::read_to_string(path) else { continue };
                for (i, line) in content.lines().enumerate() {
                    if printed >= limit { break; }
                    let matched = if case_sensitive {
                        line.contains(query)
                    } else {
                        line.to_lowercase().contains(&query_lower)
                    };
                    if matched {
                        print!("{}:{}:{}{}", path_str, i + 1, line, sep);
                        printed += 1;
                    }
                }
            }
            if stderr_tty {
                eprint!("\r\x1b[K");
                let _ = std::io::stderr().flush();
            }
        } else if loc.kind == "ssh" {
            if let Some(password) = credentials.get(&loc.id) {
                match SshClient::connect(loc, password) {
                    Ok(client) => {
                        let _ = client.grep_files_streamed(
                            &loc.path, query, &loc.excluded_paths,
                            |path, lineno, text| {
                                if printed < limit {
                                    print!("{}:{}:{}{}", path, lineno, text, sep);
                                    printed += 1;
                                }
                            },
                        );
                    }
                    Err(e) => {
                        eprintln!("rum: SSH connect failed for '{}': {}", loc.name, e);
                    }
                }
            }
        }
    }
}
