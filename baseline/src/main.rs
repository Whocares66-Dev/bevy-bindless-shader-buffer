#[path = "../../shared/bench.rs"]
mod bench;
#[cfg(feature = "profile")]
#[path = "../../shared/profile.rs"]
mod profile;

fn main() {
    bench::run("baseline");
}
