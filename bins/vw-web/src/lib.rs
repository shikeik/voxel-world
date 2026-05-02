//! vw-web — WebAssembly 入口。

use wasm_bindgen::prelude::*;

#[wasm_bindgen(start)]
pub fn main() {
    vw_app::web_main();
}
