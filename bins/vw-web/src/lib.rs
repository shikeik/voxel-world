//! vw-web — WebAssembly 入口，Fyrox 引擎集成。

use fyrox::{
    core::wasm_bindgen::{self, prelude::*},
    dpi::LogicalSize,
    engine::{executor::Executor, GraphicsContextParams},
    event_loop::EventLoop,
    window::WindowAttributes,
};
use vw_game::VoxelPlugin;

#[wasm_bindgen]
pub fn main() {
    let mut window_attributes = WindowAttributes::default();
    window_attributes.inner_size = Some(LogicalSize::new(1280.0, 720.0).into());
    window_attributes.title = "Voxel World — Web".to_string();
    window_attributes.resizable = true;

    let mut executor = Executor::from_params(
        EventLoop::new().ok(),
        GraphicsContextParams {
            window_attributes,
            vsync: true,
            msaa_sample_count: None,
            graphics_server_constructor: Default::default(),
            named_objects: false,
        },
    );
    executor.add_plugin(VoxelPlugin::default());
    executor.run()
}

// ------------------------------------------------------------------
// Pointer Lock API — JS 调用
// ------------------------------------------------------------------

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = console)]
    fn log(s: &str);
}

/// 请求锁定 canvas 指针。由 JS 在 Start 按钮点击时调用。
#[wasm_bindgen]
pub fn request_pointer_lock() {
    use web_sys::wasm_bindgen::JsCast;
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

/// 退出指针锁定。
#[wasm_bindgen]
pub fn exit_pointer_lock() {
    let document = web_sys::window().unwrap().document().unwrap();
    document.exit_pointer_lock();
}

/// 查询当前是否处于指针锁定状态。
#[wasm_bindgen]
pub fn is_pointer_locked() -> bool {
    let document = web_sys::window().unwrap().document().unwrap();
    document.pointer_lock_element().is_some()
}
