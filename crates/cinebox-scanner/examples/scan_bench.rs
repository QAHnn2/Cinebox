//! 扫描器基准：cargo run --release -p cinebox-scanner --example scan_bench -- <目录>
//! 依次测量全量扫描（解析全部 NFO）与"全部未变化"的增量扫描。

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicUsize};
use std::time::Instant;

use cinebox_scanner::{scan_folder, ScanOptions};

fn main() {
    let dir = std::env::args().nth(1).expect("用法：scan_bench <目录>");
    let cancel = AtomicBool::new(false);
    let seen = AtomicUsize::new(0);
    let none = HashSet::new();

    let t = Instant::now();
    let full = scan_folder(dir.as_ref(), &ScanOptions { cancel: &cancel, dirs_seen: &seen, known: &none, root_is_library: true });
    println!("全量：{} 部，{} 个目录，{:?}", full.movies.len(), full.dirs, t.elapsed());

    let known: HashSet<String> = full.movies.iter().map(|m| m.signature.clone()).collect();
    for i in 0..2 {
        let t = Instant::now();
        let inc = scan_folder(dir.as_ref(), &ScanOptions { cancel: &cancel, dirs_seen: &seen, known: &known, root_is_library: true });
        let skipped = inc.movies.iter().filter(|m| m.unchanged).count();
        println!("增量 #{}：{} 部，其中未变化 {}，{:?}", i + 1, inc.movies.len(), skipped, t.elapsed());
    }
}
