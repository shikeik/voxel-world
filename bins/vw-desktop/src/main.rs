//! vw-client — PC 桌面端入口。

use flexi_logger::{Duplicate, FileSpec, Logger};

fn main() {
    // 确保 logs/ 目录存在
    let _ = std::fs::create_dir_all("logs");

    // 每次启动创建新日志文件，文件名带时间戳，同时输出到终端
    Logger::try_with_env_or_str("info")
        .unwrap()
        .log_to_file(
            FileSpec::default()
                .directory("logs")
                .basename("voxel-world")
                .use_timestamp(true),
        )
        .duplicate_to_stderr(Duplicate::All)
        .start()
        .unwrap();

    let extreme = std::env::args().any(|a| a == "--extreme" || a == "-e");
    vw_app::desktop_main(extreme);
}
