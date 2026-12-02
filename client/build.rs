use std::path::Path;

fn main() -> Result<(), Box<dyn core::error::Error>> {
  let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
  let manifest_dir = Path::new(&manifest_dir);

  let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap();
  let lib_subdir = match target_os.as_str() {
    "windows" => "windows",
    "linux" => "linux",
    "macos" => "macos",
    other => panic!("unsupported target_os for vosk lib: {other}"),
  };
  let manifest_lib_dir = manifest_dir.join("lib").join(lib_subdir);

  let out_dir = std::env::var("OUT_DIR").unwrap();
  let out_dir = Path::new(&out_dir);
  let out_lib_dir = out_dir.join("lib");

  if out_lib_dir.exists() {
    std::fs::remove_dir_all(&out_lib_dir).unwrap();
  }
  std::fs::create_dir_all(&out_lib_dir).unwrap();

  for entry in std::fs::read_dir(&manifest_lib_dir)
    .expect("make sure to `just fetch-assets`")
  {
    let entry = entry.unwrap();

    if entry.file_type().unwrap().is_file() {
      std::fs::copy(entry.path(), out_lib_dir.join(entry.file_name())).unwrap();
    }
  }

  println!("cargo:rustc-link-search=native={}", out_lib_dir.display());

  if target_os == "linux" {
    println!("cargo:rustc-link-arg=-Wl,-rpath,{}", out_lib_dir.display());
    println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN");
  }

  if target_os == "macos" {
    let dylib = out_lib_dir.join("libvosk.dylib");
    for (cmd, args) in [
      ("install_name_tool", vec!["-id", "@rpath/libvosk.dylib"]),
      ("codesign", vec!["-f", "-s", "-"]),
    ] {
      let status = std::process::Command::new(cmd)
        .args(args)
        .arg(&dylib)
        .status()?;
      assert!(status.success(), "{cmd} failed on {}", dylib.display());
    }

    println!("cargo:rustc-link-arg=-Wl,-rpath,{}", out_lib_dir.display());
    println!("cargo:rustc-link-arg=-Wl,-rpath,@executable_path");
  }

  println!("cargo:rerun-if-changed={}", manifest_lib_dir.display());
  println!("cargo:rerun-if-changed=build.rs");

  Ok(())
}
