//! vw-web — WebAssembly 入口。

use wasm_bindgen::prelude::*;

#[wasm_bindgen(start)]
pub fn main() {
    vw_app::web_main();
}

#[wasm_bindgen]
pub fn request_pointer_lock() {
    let document = web_sys::window().unwrap().document().unwrap();
    let canvas = match document.query_selector("canvas") {
        Ok(Some(el)) => el.dyn_into::<web_sys::HtmlCanvasElement>().ok(),
        _ => None,
    };
    if let Some(canvas) = canvas {
        canvas.request_pointer_lock();
    } else {
        web_sys::console::warn_1(&"[vw-web] request_pointer_lock: canvas not found".into());
    }
}

#[wasm_bindgen]
pub fn exit_pointer_lock() {
    let document = web_sys::window().unwrap().document().unwrap();
    // 只有当前处于 pointer lock 状态才调用 exit，避免 NotAllowedError
    if document.pointer_lock_element().is_some() {
        document.exit_pointer_lock();
    }
}

#[wasm_bindgen]
pub fn is_pointer_locked() -> bool {
    let document = web_sys::window().unwrap().document().unwrap();
    document.pointer_lock_element().is_some()
}
