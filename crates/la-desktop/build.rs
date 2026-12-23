fn main() {
    // The built interface is placed inside the program.
    println!("cargo:rerun-if-changed=../../ui/dist");
    tauri_build::build();
}
