fn main() {
    // the MCP tool table and the command line are large in an unoptimised build; Windows gives the main thread 1 MiB, so the
    // program runs on a thread with room to spare
    let code = std::thread::Builder::new()
        .name("comparegraph".into())
        .stack_size(32 << 20)
        .spawn(comparegraph::adapters::cli::run)
        .map(|h| h.join().unwrap_or(101))
        .unwrap_or(1);
    std::process::exit(code);
}
