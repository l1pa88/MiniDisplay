use std::{env, fs, path::PathBuf};
fn main() {
    for name in ["IntelMSR", "LpcIO"] {
        let path = format!("../.local/cpu-deps/{name}.bin");
        println!("cargo:rerun-if-changed={path}");
        let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
        fs::write(
            out.join(format!("{name}.bin")),
            fs::read(path).unwrap_or_default(),
        )
        .unwrap();
    }
}
