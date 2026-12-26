//! On macOS a module's calls into Python are left for the interpreter that loads it to resolve,
//! which the linker has to be told.

fn main() {
    pyo3_build_config::add_extension_module_link_args();
}
