use std::env;

fn main() {
    println!("cargo::rerun-if-env-changed=TX_RELEASE");
    let build = if env::var("TX_RELEASE").is_ok_and(|value| value == "1") {
        "release"
    } else {
        "development"
    };
    println!("cargo::rustc-env=TX_BUILD={build}");
}
