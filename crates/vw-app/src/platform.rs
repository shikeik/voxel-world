//! 平台适配层 — 封装 Android 特有的生命周期和 JNI 调用。
#![cfg(target_os = "android")]

use winit::event_loop::EventLoopBuilder;
use winit::platform::android::EventLoopBuilderExtAndroid;

/// Android onCreate 回调：在 UI 线程上设置沉浸模式。
#[no_mangle]
pub fn android_on_create(state: &android_activity::OnCreateState) {
    set_immersive_mode_on_create(state);
}

/// Android 入口：延迟初始化（resumed 时创建 window/renderer）。
pub fn android_main(android_app: android_activity::AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info),
    );
    let mut builder = EventLoopBuilder::default();
    builder.with_android_app(android_app.clone());
    let event_loop = builder.build().unwrap();
    event_loop.set_control_flow(winit::event_loop::ControlFlow::Poll);
    let mut app = crate::App::new_android(android_app);
    event_loop.run_app(&mut app).unwrap();
}

/// 设置 Android 沉浸模式：隐藏状态栏、导航栏、刘海。
/// 在 android_on_create 中调用（UI 线程）。
fn set_immersive_mode_on_create(state: &android_activity::OnCreateState) {
    use jni::objects::JObject;

    let vm = match unsafe { jni::JavaVM::from_raw(state.vm_as_ptr() as *mut jni::sys::JavaVM) } {
        Ok(v) => v,
        Err(e) => {
            log::warn!("Failed to create JavaVM: {:?}", e);
            return;
        }
    };

    let mut env = match vm.attach_current_thread_permanently() {
        Ok(e) => e,
        Err(e) => {
            log::warn!("Failed to attach JNI thread: {:?}", e);
            return;
        }
    };

    let activity = unsafe { JObject::from_raw(state.activity_as_ptr() as jni::sys::jobject) };

    // 1. 获取 Window: activity.getWindow()
    let window = match env.call_method(
        &activity,
        "getWindow",
        "()Landroid/view/Window;",
        &[],
    ) {
        Ok(w) => match w.l() { Ok(obj) => obj, Err(e) => { log::warn!("getWindow return not object: {:?}", e); return; } },
        Err(e) => {
            log::warn!("getWindow failed: {:?}", e);
            return;
        }
    };

    // 2. 获取 DecorView: window.getDecorView()
    let decor_view = match env.call_method(
        &window,
        "getDecorView",
        "()Landroid/view/View;",
        &[],
    ) {
        Ok(v) => match v.l() { Ok(obj) => obj, Err(e) => { log::warn!("getDecorView return not object: {:?}", e); return; } },
        Err(e) => {
            log::warn!("getDecorView failed: {:?}", e);
            return;
        }
    };

    // 3. 设置 SystemUiVisibility（旧版 API，兼容性好）
    let flags = 0x00001000 // IMMERSIVE_STICKY
        | 0x00000004       // FULLSCREEN
        | 0x00000002       // HIDE_NAVIGATION
        | 0x00000400       // LAYOUT_FULLSCREEN
        | 0x00000200       // LAYOUT_HIDE_NAVIGATION
        | 0x00000100;      // LAYOUT_STABLE

    if let Err(e) = env.call_method(
        &decor_view,
        "setSystemUiVisibility",
        "(I)V",
        &[jni::objects::JValue::Int(flags)],
    ) {
        log::warn!("setSystemUiVisibility failed: {:?}", e);
        return;
    }

    // 4. 设置刘海模式（Android P+，API 28+）
    let sdk_int = env.get_static_field(
        "android/os/Build$VERSION",
        "SDK_INT",
        "I",
    ).ok().and_then(|v| v.i().ok()).unwrap_or(0);

    if sdk_int >= 28 {
        let lp = match env.call_method(
            &window,
            "getAttributes",
            "()Landroid/view/WindowManager$LayoutParams;",
            &[],
        ) {
            Ok(a) => match a.l() { Ok(obj) => obj, Err(e) => { log::warn!("getAttributes return not object: {:?}", e); return; } },
            Err(e) => {
                log::warn!("getAttributes failed: {:?}", e);
                return;
            }
        };

        if let Err(e) = env.set_field(
            &lp,
            "layoutInDisplayCutoutMode",
            "I",
            jni::objects::JValue::Int(1),
        ) {
            log::warn!("set layoutInDisplayCutoutMode failed: {:?}", e);
            return;
        }

        if let Err(e) = env.call_method(
            &window,
            "setAttributes",
            "(Landroid/view/WindowManager$LayoutParams;)V",
            &[jni::objects::JValue::Object(&lp)],
        ) {
            log::warn!("setAttributes failed: {:?}", e);
            return;
        }
    }

    log::info!("Immersive mode set in onCreate (SDK_INT={})", sdk_int);
}
