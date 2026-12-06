#![allow(dead_code, unused_imports)]
/// Test binary to exercise SSH search directly without needing a running TUI.
/// Run with: nix develop --command cargo run --bin test_ssh_search

#[path = "../app.rs"]     mod app;
#[path = "../config.rs"]  mod config;
#[path = "../crypto.rs"]  mod crypto;
#[path = "../db.rs"]      mod db;
#[path = "../search.rs"]  mod search;
#[path = "../ssh_client.rs"] mod ssh_client;

use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use tokio::sync::mpsc;

use app::{IndexedFile, NameSearchMsg, SearchTarget};
use config::{Config, credentials_plain_path, db_path};
use crypto::load_plain;
use search::{search_names_indexed_async, search_names_ssh_async};
use ssh_client::SshClient;

#[tokio::main]
async fn main() {
    let config = Config::load().expect("Failed to load config");
    let creds_path = credentials_plain_path();
    let credentials: HashMap<String, String> = load_plain(&creds_path).unwrap_or_default();

    // ── Check DB index for nixos entries ──────────────────────────────────
    println!("=== Checking DB index ===");
    let db_file = db_path();
    match db::open_db(&db_file) {
        Ok(conn) => {
            match db::load_all_files(&conn, &config.locations) {
                Ok(files) => {
                    let linux1_id = "loc_18e32bbcefe6faf9";
                    let linux1_files: Vec<_> = files.iter().filter(|f| f.location_id == linux1_id).collect();
                    let linux1_dirs: Vec<_> = linux1_files.iter().filter(|f| f.is_dir).collect();
                    println!("  Total DB entries for linux1: {} ({} dirs, {} files)",
                        linux1_files.len(), linux1_dirs.len(), linux1_files.len() - linux1_dirs.len());
                    let nixos_dirs: Vec<_> = linux1_dirs.iter()
                        .filter(|f| f.path.to_lowercase().contains("nixos"))
                        .collect();
                    println!("  linux1 dirs containing 'nixos': {}", nixos_dirs.len());
                    for f in nixos_dirs.iter().take(10) {
                        println!("    {}", f.path);
                    }

                    // Run indexed search
                    println!("\n=== search_names_indexed_async(\"nixos\", Folders) ===");
                    let file_index: Arc<RwLock<Vec<IndexedFile>>> = Arc::new(RwLock::new(files));
                    let (tx, mut rx) = mpsc::channel::<NameSearchMsg>(512);
                    let (_cancel_tx, cancel_rx) = mpsc::channel::<()>(1);
                    search_names_indexed_async(
                        "nixos".to_string(), file_index, None,
                        std::collections::HashMap::new(),
                        SearchTarget::Folders, true, false, tx, cancel_rx,
                    );
                    let mut indexed_count = 0;
                    loop {
                        match rx.recv().await {
                            Some(NameSearchMsg::Batch(r)) => {
                                for x in &r { println!("  IDX MATCH: {} (is_dir={})", x.file.path, x.file.is_dir); }
                                indexed_count += r.len();
                            }
                            Some(NameSearchMsg::Done { .. }) => { println!("  DONE"); break; }
                            Some(NameSearchMsg::Error(e)) => { println!("  ERROR: {}", e); break; }
                            _ => {}
                        }
                    }
                    println!("Indexed results: {}", indexed_count);
                }
                Err(e) => println!("  load_all_files failed: {}", e),
            }
        }
        Err(e) => println!("  open_db failed: {}", e),
    }

    let ssh_loc = config.locations.iter()
        .find(|l| l.kind == "ssh" && l.enabled)
        .expect("No enabled SSH location found");

    println!("SSH location: {} (id={})", ssh_loc.name, ssh_loc.id);

    let password = credentials.get(&ssh_loc.id)
        .expect("No credential for SSH location");

    let client = SshClient::connect(ssh_loc, password).expect("SSH connect failed");
    println!("Connected OK.");

    // Test: is nixos a symlink or real dir?
    println!("\n-- stat /mnt/storage/backup/remote/nixos --");
    let _ = client.exec_streamed("stat /mnt/storage/backup/remote/nixos 2>&1", |l| println!("  {}", l));

    // Test: what does ls -la show for nixos (with symlink indicator)?
    println!("\n-- ls -la /mnt/storage/backup/remote/ | grep nixos --");
    let _ = client.exec_streamed("ls -la /mnt/storage/backup/remote/ 2>/dev/null | grep nixos", |l| println!("  {}", l));

    // Test: find from the exact parent dir
    println!("\n-- find /mnt/storage/backup/remote -maxdepth 1 -type d --");
    let _ = client.exec_streamed("find /mnt/storage/backup/remote -maxdepth 1 -type d 2>/dev/null", |l| println!("  {}", l));

    // Test: find with -type l (symlinks)
    println!("\n-- find /mnt/storage/backup/remote -maxdepth 1 -type l --");
    let _ = client.exec_streamed("find /mnt/storage/backup/remote -maxdepth 1 -type l 2>/dev/null", |l| println!("  {}", l));

    // Test: find -L with maxdepth 3 looking for nixos specifically
    println!("\n-- find -L /mnt/storage -maxdepth 3 -type d -name nixos --");
    let _ = client.exec_streamed("find -L /mnt/storage -maxdepth 3 -type d -name nixos 2>/dev/null", |l| println!("  {}", l));

    // Test: the full find list from the search (first 20 lines) to see what paths appear
    println!("\n-- first 20 dirs from full find /mnt/storage -mindepth 1 -type d --");
    let _ = client.exec_streamed("find /mnt/storage -mindepth 1 -type d 2>/dev/null | head -20", |l| println!("  {}", l));

    // Test: grep for backup/remote/nixos in the full find output
    println!("\n-- find /mnt/storage -mindepth 1 -type d | grep nixos --");
    let _ = client.exec_streamed("find /mnt/storage -mindepth 1 -type d 2>/dev/null | grep nixos", |l| println!("  {}", l));

    // Test: also check /mnt/storage/backup with ls to see all entries
    println!("\n-- ls /mnt/storage/backup/ --");
    let _ = client.exec_streamed("ls /mnt/storage/backup/ 2>/dev/null", |l| println!("  {}", l));

    // Now run the search
    println!("\n=== search_names_ssh_async(\"nixos\") ===");
    let (tx, mut rx) = mpsc::channel::<NameSearchMsg>(256);
    let (_cancel_tx, cancel_rx) = mpsc::channel::<()>(1);

    search_names_ssh_async(
        "nixos".to_string(),
        ssh_loc.clone(),
        credentials.clone(),
        SearchTarget::Folders,
        true,  // consecutive
        false, // case insensitive
        tx,
        cancel_rx,
    );

    let mut result_count = 0usize;
    loop {
        match rx.recv().await {
            Some(NameSearchMsg::Batch(results)) => {
                for r in &results { println!("  MATCH: {}", r.file.path); }
                result_count += results.len();
            }
            Some(NameSearchMsg::Searching { count, current_dir, .. }) => {
                if count > 0 {
                    println!("  STATUS: {} — {}", count, current_dir);
                } else {
                    println!("  STATUS: {}", current_dir);
                }
            }
            Some(NameSearchMsg::Done { .. }) => { println!("  DONE"); break; }
            Some(NameSearchMsg::Error(e)) => { eprintln!("  ERROR: {}", e); break; }
            Some(NameSearchMsg::IndexProgress { processed, total }) => {
                println!("  INDEX: {}/{}", processed, total);
            }
            None => { println!("  channel closed"); break; }
        }
    }
    println!("\nTotal results: {}", result_count);
}
