//! vw-client — PC 入口，Fyrox 引擎集成。

use fyrox::engine::executor::Executor;
use fyrox::engine::GraphicsContextParams;
use fyrox::event_loop::EventLoop;
use fyrox::window::WindowAttributes;
use vw_game::{FrameRateConfig, VoxelPlugin};

fn main() {
    // 帧率配置：默认无限制 + VSync 关闭
    // 可改为 FrameRateConfig::vsync_60() 或 FrameRateConfig::fixed_30() 等预设
    let frame_rate_config = FrameRateConfig::default();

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
            vsync: frame_rate_config.vsync,
            msaa_sample_count: None,
            graphics_server_constructor: Default::default(),
            named_objects: false,
        },
    );
    executor.set_desired_update_rate(frame_rate_config.logic_rate());
    executor.add_plugin(VoxelPlugin::default().with_frame_rate_config(frame_rate_config));
    executor.run();
}
