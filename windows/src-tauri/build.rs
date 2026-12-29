use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    if env::var("TARGET").as_deref() == Ok("x86_64-pc-windows-gnu") {
        omit_duplicate_gcc_manifest();
    }
    println!("cargo:rerun-if-changed=app.manifest");
    let windows = tauri_build::WindowsAttributes::new().app_manifest(include_str!("app.manifest"));
    tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(windows))
        .expect("No se pudieron generar los recursos de Nexo");
}

// Some MinGW distributions inject a second executable manifest. Keep GCC's
// other startup files, and scope the override to the Nexo binary only.
fn omit_duplicate_gcc_manifest() {
    let linker = env::var_os("RUSTC_LINKER").unwrap_or_else(|| "gcc".into());
    let Ok(output) = Command::new(linker).arg("-dumpspecs").output() else {
        return;
    };
    let specs = String::from_utf8_lossy(&output.stdout);
    let Some(line) = specs.lines().skip_while(|l| *l != "*endfile:").nth(1) else {
        return;
    };
    let default = "%{!shared:%:if-exists(default-manifest.o%s)}";
    if line.contains(default) {
        let path = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("nexo.specs");
        fs::write(
            &path,
            format!("*endfile:\n{}\n\n", line.replace(default, "")),
        )
        .unwrap();
        println!("cargo:rustc-link-arg-bin=nexo=-specs={}", path.display());
    }
}
