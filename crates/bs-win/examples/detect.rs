//! Prints detected browsers, theme, monitor and memory. Run: cargo run -p bs-win --example detect

fn main() {
    for b in bs_win::registry::detect_browsers() {
        println!(
            "{:>2} {:<26} {}",
            b.display_order, b.name, b.executable_path
        );
        match bs_win::icon::extract(&b.executable_path, 0) {
            Some(i) => println!("   icon {}x{}", i.width, i.height),
            None => println!("   icon: none"),
        }
    }
    println!("dark theme: {}", bs_win::theme::system_is_dark());
    println!("monitor: {:?}", bs_win::monitor::under_cursor());
    let m = bs_win::memory::current();
    println!(
        "private {} KB, working set {} KB",
        m.private_bytes / 1024,
        m.working_set_bytes / 1024
    );
}
