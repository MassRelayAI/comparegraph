//! The `scoregraph` binary: the command line is `scoregraph::run_args` (src/lib.rs); this prints what it returns.
use std::io::Write;

fn main() {
    let o = scoregraph::run_args(std::env::args_os());
    // a closed reader (`scoregraph index --markdown | head -1`) ends quietly, as a filter does
    let _ = std::io::stdout().lock().write_all(o.stdout.as_bytes());
    let _ = std::io::stderr().lock().write_all(o.stderr.as_bytes());
    std::process::exit(o.code);
}
