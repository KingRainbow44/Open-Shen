fn main() {
    // `static_loader!` reads the folder at compile time, so a new file must rebuild the crate.
    println!("cargo::rerun-if-changed=../../locales");
}
