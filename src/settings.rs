//! Plugin-wide settings persisted through the host's key/value storage.
//! The IntelliJ version stored these per project; OpenIDEA's `storage`
//! capability is plugin-wide, which is documented in the README.

use openidea_plugin::host::storage;

const KEYWORD: &str = "cnsharp.git.deleteBranches.keyword";
const EXTENSIONS: &str = "cnsharp.git.export.extensions";
const OUTPUT_DIR: &str = "cnsharp.git.export.outputDir";
const AS_ZIP: &str = "cnsharp.git.export.asZip";

fn get(key: &str) -> String {
    storage::get(key).ok().flatten().unwrap_or_default()
}

fn set(key: &str, value: &str) {
    let _ = storage::set(key, value);
}

pub fn keyword() -> String {
    get(KEYWORD)
}

pub fn set_keyword(value: &str) {
    set(KEYWORD, value);
}

pub fn extensions() -> String {
    get(EXTENSIONS)
}

pub fn output_dir() -> String {
    get(OUTPUT_DIR)
}

pub fn as_zip() -> bool {
    let value = get(AS_ZIP);
    value.is_empty() || value == "true"
}

pub fn set_export(extensions: &str, output_dir: &str, as_zip: bool) {
    set(EXTENSIONS, extensions);
    set(OUTPUT_DIR, output_dir);
    set(AS_ZIP, if as_zip { "true" } else { "false" });
}
