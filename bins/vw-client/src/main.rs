//! vw-client — PC 入口，Fyrox 引擎集成。

use fyrox::engine::executor::Executor;
use fyrox::engine::GraphicsContextParams;
use fyrox::event_loop::EventLoop;
use fyrox::window::WindowAttributes;
use vw_game::VoxelPlugin;

fn main() {
    let event_loop = EventLoop::new().unwrap();
    let mut executor = Executor::from_params(
        Some(event_loop),
        GraphicsContextParams {
            window_attributes: {
                let mut attrs = WindowAttributes::default();
                attrs.title = "Voxel World — FPS Camera".to_string();
                attrs.resizable = true;
                attrs
            },
            vsync: true,
            msaa_sample_count: None,
            graphics_server_constructor: Default::default(),
            named_objects: false,
        },
    );
    executor.add_plugin(VoxelPlugin::default());
    executor.run();
}
