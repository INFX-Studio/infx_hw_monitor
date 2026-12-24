//! INFX HW Monitor 진입점입니다.

mod version;

use version::Version;

fn main() {
    if std::env::args().skip(1).any(|arg| arg == "--version") {
        println!("{}", Version::current());
        return;
    }

    println!("INFX HW Monitor {}", Version::current());
}
