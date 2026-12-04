//! Two-process check. Terminal 1: `cargo run -p bs-win --example single_instance`
//! (waits 10 s), terminal 2: same command with a URL argument.

use bs_win::single_instance::{Instance, acquire};

fn main() {
    let arg = std::env::args().nth(1).unwrap_or_default();
    match acquire(|m| println!("primary received: {m:?}")).expect("acquire") {
        Instance::Primary(_p) => {
            println!("primary, waiting 10 s");
            std::thread::sleep(std::time::Duration::from_secs(10));
        }
        Instance::Secondary(s) => {
            s.send(&arg).expect("send");
            println!("secondary sent {arg:?}");
        }
    }
}
