//! vw-android — Android 入口。
//!
//! 所有应用逻辑在 vw-app crate 中；本 crate 仅负责调用 android_main。

use android_activity::AndroidApp;

#[no_mangle]
fn android_main(app: AndroidApp) {
    vw_app::android_main(app);
}
