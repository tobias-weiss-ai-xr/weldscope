use wasm_bindgen::prelude::*;

/// Built-in sim recipes as a JSON array, embedded at compile time so the
/// static GitHub Pages site needs no fetches outside `web/`:
///
/// ```json
/// [{"name": "<file stem>", "kind": "preset"|"scenario", "json": "<SimConfig recipe>"}]
/// ```
///
/// `preset` = sensor/recipe files from `config/presets/*.json`,
/// `scenario` = welding scenarios from `config/presets/scenarios/*.json`.
#[wasm_bindgen]
pub fn builtin_presets_json() -> String {
    // shortcut: empty until the campaign tasks embed the preset files
    "[]".to_string()
}
