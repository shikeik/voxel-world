//! vw-client — PC 桌面端入口。

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info"))
        .format_timestamp_secs()
        .init();
    vw_app::desktop_main();
}
