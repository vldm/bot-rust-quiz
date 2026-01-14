pub mod app;
pub mod quiz;

use leptos::*;

#[wasm_bindgen::prelude::wasm_bindgen]
pub fn hydrate() {
    console_error_panic_hook::set_once();
    mount_to_body(app::App);
}
