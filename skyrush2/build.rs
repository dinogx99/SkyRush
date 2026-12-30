//! Puts the icon and the version into the program file.

fn main() {
    println!("cargo:rerun-if-changed=sky.rc");
    println!("cargo:rerun-if-changed=sky.ico");
    let out = format!("{}/sky.o", std::env::var("OUT_DIR").unwrap());
    match std::process::Command::new("windres").args(["sky.rc", "-O", "coff", "-o", &out]).status() {
        Ok(s) if s.success() => println!("cargo:rustc-link-arg-bin=SkyRush2={out}"),
        _ => println!("cargo:warning=windres is missing: the program gets no icon"),
    }
}
