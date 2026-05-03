//! 渲染器错误类型。

/// WgpuRenderer 初始化或运行时错误。
#[derive(Debug)]
pub enum RendererError {
    /// 无法创建窗口 surface。
    SurfaceCreate(wgpu::CreateSurfaceError),
    /// 找不到兼容的 GPU 适配器。
    AdapterNotFound,
    /// 请求 wgpu 设备失败。
    DeviceRequestFailed(wgpu::RequestDeviceError),
}

impl std::fmt::Display for RendererError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RendererError::SurfaceCreate(e) => write!(f, "Failed to create surface: {}", e),
            RendererError::AdapterNotFound => write!(f, "No compatible GPU adapter found"),
            RendererError::DeviceRequestFailed(e) => {
                write!(f, "Failed to request wgpu device: {}", e)
            }
        }
    }
}

impl std::error::Error for RendererError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            RendererError::SurfaceCreate(e) => Some(e),
            RendererError::DeviceRequestFailed(e) => Some(e),
            _ => None,
        }
    }
}
