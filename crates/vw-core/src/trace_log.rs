//! 通用单次逻辑链跟踪日志与断言。
//!
//! 支持两种模式：
//! - **追踪模式**：`flow_step!` 打印节点状态
//! - **断言模式**：`flow_assert!` 验证节点条件，标记 [✅PASS] / [❌FAIL]
//!
//! 支持跨节点变量存储：`flow_store!` / `flow_get!`，供后续断言引用。
//!
//! 用法：
//! ```rust,ignore
//! vw_core::trace_log::flow_begin();
//! vw_core::flow_step!("move_vec={:?}", input.move_vec);
//! vw_core::flow_assert!("move_vec应非零", input.move_vec != Vec2::ZERO);
//! vw_core::flow_store!("joy", [joy.x, joy.y]);
//! vw_core::trace_log::flow_end(); // 自动汇总 PASS/FAIL
//! ```

use std::cell::RefCell;
use std::collections::HashMap;

// ------------------------------------------------------------------
// FlowVar：跨节点存储的变量类型
// ------------------------------------------------------------------

/// 逻辑流中可存储的变量值。
#[derive(Debug, Clone)]
pub enum FlowVar {
    F32(f32),
    I32(i32),
    Bool(bool),
    /// 二维向量（如 Vec2）。
    F32Array2([f32; 2]),
    /// 三维向量（如 Vec3）。
    F32Array3([f32; 3]),
    String(String),
}

impl FlowVar {
    pub fn as_f32(&self) -> Option<f32> {
        match self { FlowVar::F32(v) => Some(*v), _ => None }
    }
    pub fn as_i32(&self) -> Option<i32> {
        match self { FlowVar::I32(v) => Some(*v), _ => None }
    }
    pub fn as_bool(&self) -> Option<bool> {
        match self { FlowVar::Bool(v) => Some(*v), _ => None }
    }
    pub fn as_f32_array_2(&self) -> Option<[f32; 2]> {
        match self { FlowVar::F32Array2(v) => Some(*v), _ => None }
    }
    pub fn as_f32_array_3(&self) -> Option<[f32; 3]> {
        match self { FlowVar::F32Array3(v) => Some(*v), _ => None }
    }
    pub fn as_string(&self) -> Option<&str> {
        match self { FlowVar::String(v) => Some(v), _ => None }
    }
}

impl From<f32> for FlowVar {
    fn from(v: f32) -> Self { FlowVar::F32(v) }
}
impl From<i32> for FlowVar {
    fn from(v: i32) -> Self { FlowVar::I32(v) }
}
impl From<bool> for FlowVar {
    fn from(v: bool) -> Self { FlowVar::Bool(v) }
}
impl From<[f32; 2]> for FlowVar {
    fn from(v: [f32; 2]) -> Self { FlowVar::F32Array2(v) }
}
impl From<[f32; 3]> for FlowVar {
    fn from(v: [f32; 3]) -> Self { FlowVar::F32Array3(v) }
}
impl From<String> for FlowVar {
    fn from(v: String) -> Self { FlowVar::String(v) }
}
impl From<&str> for FlowVar {
    fn from(v: &str) -> Self { FlowVar::String(v.to_string()) }
}

// ------------------------------------------------------------------
// 状态
// ------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FlowState {
    Idle,
    Running,
    Done,
}

thread_local! {
    static FLOW_STATE: RefCell<FlowState> = RefCell::new(FlowState::Idle);
    static FLOW_LOGGED: RefCell<Vec<&'static str>> = RefCell::new(Vec::new());
    static FLOW_ASSERT_KEYS: RefCell<Vec<&'static str>> = RefCell::new(Vec::new());
    static FLOW_PASS_COUNT: RefCell<usize> = RefCell::new(0);
    static FLOW_FAIL_COUNT: RefCell<usize> = RefCell::new(0);
    static FLOW_VARS: RefCell<HashMap<&'static str, FlowVar>> = RefCell::new(HashMap::new());
}

// ------------------------------------------------------------------
// 工具函数
// ------------------------------------------------------------------

/// 从 `std::any::type_name::<__Marker>()` 的输出中提取函数名。
///
/// 输入如 `"crate::mod::func::__Marker"` 或 `"crate::mod::func::{{closure}}::__Marker"`。
/// 输出如 `"func"` 或 `"{{closure}}"`。
pub fn extract_fn_name(type_name: &str) -> &str {
    type_name.rsplit("::").nth(1).unwrap_or("?")
}

fn format_key(key: &'static str, fn_name: &str) -> String {
    // key = "module_path:line"
    match key.rfind(':') {
        Some(i) => format!("{}::{}:{}", &key[..i], fn_name, &key[i + 1..]),
        None => format!("{}::{}", key, fn_name),
    }
}

// ------------------------------------------------------------------
// 流控制
// ------------------------------------------------------------------

/// 开始新一轮逻辑流。如果当前不是 Idle 状态则忽略。
pub fn flow_begin() {
    FLOW_STATE.with(|s| {
        let mut state = s.borrow_mut();
        if *state == FlowState::Idle {
            *state = FlowState::Running;
            log::info!("[Flow] ===== BEGIN =====");
        }
    });
}

/// 逻辑流中的过程节点。只有流处于 Running 状态且该 key 未打印过时才输出。
pub fn flow_step(key: &'static str, fn_name: &str, msg: String) {
    FLOW_STATE.with(|s| {
        if *s.borrow() != FlowState::Running {
            return;
        }
        FLOW_LOGGED.with(|logged| {
            let mut set = logged.borrow_mut();
            if !set.contains(&key) {
                log::info!("[Flow] {} | {}", format_key(key, fn_name), msg);
                set.push(key);
            }
        });
    });
}

/// 断言节点内部实现。
pub fn flow_assert_impl(
    key: &'static str,
    fn_name: &str,
    desc: &'static str,
    cond: bool,
    cond_str: &'static str,
    detail: Option<String>,
) {
    FLOW_STATE.with(|s| {
        if *s.borrow() != FlowState::Running {
            return;
        }
        FLOW_ASSERT_KEYS.with(|keys| {
            let mut set = keys.borrow_mut();
            if !set.contains(&key) {
                let loc = format_key(key, fn_name);
                if cond {
                    if let Some(d) = detail {
                        log::info!("[Flow] {} | [✅PASS] {} | {} | {}", loc, desc, cond_str, d);
                    } else {
                        log::info!("[Flow] {} | [✅PASS] {} | {}", loc, desc, cond_str);
                    }
                    FLOW_PASS_COUNT.with(|c| *c.borrow_mut() += 1);
                } else {
                    if let Some(d) = detail {
                        log::error!("[Flow] {} | [❌FAIL] {} | {} | {}", loc, desc, cond_str, d);
                    } else {
                        log::error!("[Flow] {} | [❌FAIL] {} | {}", loc, desc, cond_str);
                    }
                    FLOW_FAIL_COUNT.with(|c| *c.borrow_mut() += 1);
                }
                set.push(key);
            }
        });
    });
}

/// 结束当前逻辑流。之后所有节点不再输出，直到 `flow_reset()`。
pub fn flow_end() {
    FLOW_STATE.with(|s| {
        let mut state = s.borrow_mut();
        if *state == FlowState::Running {
            *state = FlowState::Done;
            let pass = FLOW_PASS_COUNT.with(|c| *c.borrow());
            let fail = FLOW_FAIL_COUNT.with(|c| *c.borrow());
            if pass > 0 || fail > 0 {
                if fail == 0 {
                    log::info!("[Flow] ===== END ({} PASS) =====", pass);
                } else {
                    log::error!("[Flow] ===== END ({} PASS, {} FAIL) =====", pass, fail);
                }
            } else {
                log::info!("[Flow] ===== END =====");
            }
        }
    });
}

/// 重置流状态，允许开始新一轮。
pub fn flow_reset() {
    FLOW_STATE.with(|s| *s.borrow_mut() = FlowState::Idle);
    FLOW_LOGGED.with(|l| l.borrow_mut().clear());
    FLOW_ASSERT_KEYS.with(|k| k.borrow_mut().clear());
    FLOW_PASS_COUNT.with(|c| *c.borrow_mut() = 0);
    FLOW_FAIL_COUNT.with(|c| *c.borrow_mut() = 0);
    FLOW_VARS.with(|v| v.borrow_mut().clear());
}

// ------------------------------------------------------------------
// 变量存储
// ------------------------------------------------------------------

/// 在流中存储变量。只有流处于 Running 时才生效。
pub fn flow_store_impl(key: &'static str, value: FlowVar) {
    FLOW_STATE.with(|s| {
        if *s.borrow() == FlowState::Running {
            FLOW_VARS.with(|vars| {
                vars.borrow_mut().insert(key, value);
            });
        }
    });
}

/// 读取流中存储的变量。
pub fn flow_get_impl(key: &str) -> Option<FlowVar> {
    FLOW_VARS.with(|vars| vars.borrow().get(key).cloned())
}

// ------------------------------------------------------------------
// 宏
// ------------------------------------------------------------------

/// 自动以 `模块路径::函数名:行号` 为 key 的 `flow_step` 宏。
#[macro_export]
macro_rules! flow_step {
    ($($arg:tt)*) => {{
        struct __FlowMarker;
        let fn_name = $crate::trace_log::extract_fn_name(std::any::type_name::<__FlowMarker>());
        $crate::trace_log::flow_step(
            concat!(module_path!(), ":", line!()),
            fn_name,
            format!($($arg)*),
        )
    }};
}

/// 断言节点。自动提取函数名，验证条件并标记 [✅PASS] / [❌FAIL]。
///
/// 两种形式：
/// - `flow_assert!("描述", 条件)`
/// - `flow_assert!("描述", 条件, "调试信息={}, {}", a, b)`
#[macro_export]
macro_rules! flow_assert {
    ($desc:expr, $cond:expr) => {{
        struct __FlowMarker;
        let fn_name = $crate::trace_log::extract_fn_name(std::any::type_name::<__FlowMarker>());
        $crate::trace_log::flow_assert_impl(
            concat!(module_path!(), ":", line!()),
            fn_name,
            $desc,
            $cond,
            stringify!($cond),
            None,
        )
    }};
    ($desc:expr, $cond:expr, $($fmt:tt)*) => {{
        struct __FlowMarker;
        let fn_name = $crate::trace_log::extract_fn_name(std::any::type_name::<__FlowMarker>());
        $crate::trace_log::flow_assert_impl(
            concat!(module_path!(), ":", line!()),
            fn_name,
            $desc,
            $cond,
            stringify!($cond),
            Some(format!($($fmt)*)),
        )
    }};
}

/// 在流中存储变量。
#[macro_export]
macro_rules! flow_store {
    ($key:expr, $value:expr) => {
        $crate::trace_log::flow_store_impl($key, $crate::trace_log::FlowVar::from($value))
    };
}

/// 读取流中存储的变量。
#[macro_export]
macro_rules! flow_get {
    ($key:expr) => {
        $crate::trace_log::flow_get_impl($key)
    };
}

// ------------------------------------------------------------------
// 旧 API（兼容已有代码）
// ------------------------------------------------------------------

thread_local! {
    static TRACE_KEYS: RefCell<std::collections::HashSet<&'static str>> = RefCell::new(std::collections::HashSet::new());
}

/// 本逻辑链内，每个 key 只打印一次日志。
pub fn trace_once(key: &'static str, msg: String) {
    TRACE_KEYS.with(|keys| {
        let mut set = keys.borrow_mut();
        if !set.contains(key) {
            log::info!("[Trace] {} | {}", key, msg);
            set.insert(key);
        }
    });
}

/// 逻辑链起点调用：清空所有标记，开始新一轮跟踪。
pub fn trace_reset() {
    TRACE_KEYS.with(|keys| {
        keys.borrow_mut().clear();
    });
}

// ------------------------------------------------------------------
// 测试
// ------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn reset() {
        flow_reset();
    }

    #[test]
    fn test_extract_fn_name() {
        assert_eq!(extract_fn_name("crate::mod::func::__Marker"), "func");
        assert_eq!(extract_fn_name("crate::mod::func::{{closure}}::__Marker"), "{{closure}}");
        assert_eq!(extract_fn_name("a::b::__Marker"), "b");
        assert_eq!(extract_fn_name("__Marker"), "?");
    }

    #[test]
    fn test_format_key() {
        assert_eq!(format_key("vw_app::input:153", "build"), "vw_app::input::build:153");
        assert_eq!(format_key("vw_game:42", "update"), "vw_game::update:42");
    }

    #[test]
    fn test_flow_prints_once() {
        reset();
        flow_begin();
        flow_step("A", "test", "a".into());
        flow_step("B", "test", "b".into());
        flow_step("A", "test", "a2".into()); // 重复 key，不应再打印
        flow_end();

        let logged = FLOW_LOGGED.with(|l| l.borrow().clone());
        assert_eq!(logged, vec!["A", "B"]);
        assert_eq!(FLOW_STATE.with(|s| *s.borrow()), FlowState::Done);
    }

    #[test]
    fn test_flow_no_print_before_begin() {
        reset();
        flow_step("A", "test", "a".into()); // 未 begin，不打印
        flow_begin();
        flow_step("A", "test", "a".into()); // begin 后才打印
        flow_end();

        let logged = FLOW_LOGGED.with(|l| l.borrow().clone());
        assert_eq!(logged, vec!["A"]);
    }

    #[test]
    fn test_flow_no_print_after_end() {
        reset();
        flow_begin();
        flow_step("A", "test", "a".into());
        flow_end();
        flow_step("B", "test", "b".into()); // end 后，不打印

        let logged = FLOW_LOGGED.with(|l| l.borrow().clone());
        assert_eq!(logged, vec!["A"]);
    }

    #[test]
    fn test_flow_reset_allows_new_round() {
        reset();
        flow_begin();
        flow_step("A", "test", "a".into());
        flow_end();

        let logged1 = FLOW_LOGGED.with(|l| l.borrow().clone());
        assert_eq!(logged1, vec!["A"]);

        flow_reset();
        flow_begin();
        flow_step("A", "test", "a2".into()); // 重置后可以再次打印
        flow_end();

        let logged2 = FLOW_LOGGED.with(|l| l.borrow().clone());
        assert_eq!(logged2, vec!["A"]);
    }

    #[test]
    fn test_flow_multiple_loops() {
        reset();
        for i in 0..5 {
            if i == 2 {
                flow_begin();
            }
            flow_step("X", "test", format!("loop-{}", i));
            flow_step("Y", "test", format!("loop-{}", i));
            if i == 2 {
                flow_end();
            }
        }

        let logged = FLOW_LOGGED.with(|l| l.borrow().clone());
        assert_eq!(logged, vec!["X", "Y"]);
    }

    #[test]
    fn test_flow_branching() {
        reset();
        flow_begin();

        let condition = true;
        if condition {
            flow_step("Branch-A", "test", "taken".into());
        } else {
            flow_step("Branch-B", "test", "not-taken".into());
        }

        flow_step("Common", "test", "always".into());
        flow_end();

        let logged = FLOW_LOGGED.with(|l| l.borrow().clone());
        assert_eq!(logged, vec!["Branch-A", "Common"]);
    }

    #[test]
    fn test_flow_nested_begin_ignored() {
        reset();
        flow_begin();
        flow_step("A", "test", "a".into());
        flow_begin(); // 嵌套 begin，应被忽略
        flow_step("B", "test", "b".into());
        flow_end();

        let logged = FLOW_LOGGED.with(|l| l.borrow().clone());
        assert_eq!(logged, vec!["A", "B"]);
        assert_eq!(FLOW_STATE.with(|s| *s.borrow()), FlowState::Done);
    }

    #[test]
    fn test_flow_reset_without_end() {
        reset();
        flow_begin();
        flow_step("A", "test", "a".into());

        let logged_before = FLOW_LOGGED.with(|l| l.borrow().clone());
        assert_eq!(logged_before, vec!["A"]);

        flow_reset(); // 未 end 直接 reset
        flow_step("B", "test", "b".into()); // 重置后状态为 Idle，不打印

        let logged_after = FLOW_LOGGED.with(|l| l.borrow().clone());
        assert!(logged_after.is_empty());
        assert_eq!(FLOW_STATE.with(|s| *s.borrow()), FlowState::Idle);
    }

    #[test]
    fn test_flow_empty() {
        reset();
        flow_begin();
        flow_end(); // 无 step 直接结束

        let logged = FLOW_LOGGED.with(|l| l.borrow().clone());
        assert!(logged.is_empty());
        assert_eq!(FLOW_STATE.with(|s| *s.borrow()), FlowState::Done);
    }

    #[test]
    fn test_flow_many_steps() {
        reset();
        flow_begin();
        for i in 0..100 {
            flow_step("X", "test", format!("{}", i)); // 同一 key，只打印一次
        }
        flow_end();

        let logged = FLOW_LOGGED.with(|l| l.borrow().clone());
        assert_eq!(logged, vec!["X"]);
    }

    #[test]
    fn test_flow_multithread_isolation() {
        use std::thread;

        reset();
        flow_begin();
        flow_step("Main", "test", "main-thread".into());

        let handle = thread::spawn(|| {
            // 子线程有自己的 thread_local 状态，未 begin，不应打印
            flow_step("Child", "test", "child-thread".into());
            // 子线程独立 begin
            flow_begin();
            flow_step("Child", "test", "child-thread".into());
            flow_end();
            FLOW_LOGGED.with(|l| l.borrow().clone())
        });

        let child_logged = handle.join().unwrap();
        flow_end();

        let main_logged = FLOW_LOGGED.with(|l| l.borrow().clone());

        assert_eq!(main_logged, vec!["Main"]);
        assert_eq!(child_logged, vec!["Child"]);
    }

    #[test]
    fn test_flow_assert_pass() {
        reset();
        flow_begin();
        flow_assert_impl("K", "test", "条件为真", true, "true", None);
        flow_end();

        let pass = FLOW_PASS_COUNT.with(|c| *c.borrow());
        let fail = FLOW_FAIL_COUNT.with(|c| *c.borrow());
        assert_eq!(pass, 1);
        assert_eq!(fail, 0);
    }

    #[test]
    fn test_flow_assert_fail() {
        reset();
        flow_begin();
        flow_assert_impl("K", "test", "条件为假", false, "false", None);
        flow_end();

        let pass = FLOW_PASS_COUNT.with(|c| *c.borrow());
        let fail = FLOW_FAIL_COUNT.with(|c| *c.borrow());
        assert_eq!(pass, 0);
        assert_eq!(fail, 1);
    }

    #[test]
    fn test_flow_assert_once_per_key() {
        reset();
        flow_begin();
        for _ in 0..5 {
            flow_assert_impl("K", "test", "循环断言", true, "true", None);
        }
        flow_end();

        let pass = FLOW_PASS_COUNT.with(|c| *c.borrow());
        assert_eq!(pass, 1);
    }

    #[test]
    fn test_flow_assert_no_print_outside() {
        reset();
        flow_assert_impl("K", "test", "未开始流", true, "true", None);
        assert_eq!(FLOW_PASS_COUNT.with(|c| *c.borrow()), 0);
        assert_eq!(FLOW_FAIL_COUNT.with(|c| *c.borrow()), 0);
    }

    #[test]
    fn test_flow_assert_independent_from_step() {
        reset();
        flow_begin();
        flow_step("K", "test", "step".into());
        flow_assert_impl("K", "test", "同key断言", true, "true", None);
        flow_end();

        // step 和 assert 使用独立的 key 集合，同 key 不应互相阻塞
        let logged = FLOW_LOGGED.with(|l| l.borrow().clone());
        assert_eq!(logged, vec!["K"]);
        let pass = FLOW_PASS_COUNT.with(|c| *c.borrow());
        assert_eq!(pass, 1);
    }

    #[test]
    fn test_flow_store_and_get() {
        reset();
        flow_begin();
        flow_store_impl("joy", FlowVar::F32Array2([0.5, -0.3]));
        let v = flow_get_impl("joy");
        assert!(v.is_some());
        assert_eq!(v.unwrap().as_f32_array_2(), Some([0.5, -0.3]));
        flow_end();
    }

    #[test]
    fn test_flow_store_overwrite() {
        reset();
        flow_begin();
        flow_store_impl("speed", FlowVar::F32(8.0));
        flow_store_impl("speed", FlowVar::F32(16.0));
        let v = flow_get_impl("speed");
        assert_eq!(v.unwrap().as_f32(), Some(16.0));
        flow_end();
    }

    #[test]
    fn test_flow_store_outside_flow() {
        reset();
        flow_store_impl("x", FlowVar::I32(42));
        let v = flow_get_impl("x");
        assert!(v.is_none()); // 流未开始，存储无效
    }

    #[test]
    fn test_flow_vars_cleared_on_reset() {
        reset();
        flow_begin();
        flow_store_impl("x", FlowVar::I32(42));
        flow_end();
        flow_reset();
        let v = flow_get_impl("x");
        assert!(v.is_none());
    }
}
