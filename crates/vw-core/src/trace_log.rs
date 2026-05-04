//! 通用逻辑链跟踪日志与断言（支持多线程 / 跨线程流）。
//!
//! ## 什么时候用
//!
//! 当你需要：
//! - 追踪一条逻辑链的完整执行路径（如"摇杆按下 → 输入计算 → 玩家移动"）
//! - 在链上各节点验证断言（PASS/FAIL），快速定位哪一步断了
//! - 跨线程/异步场景追踪同一条逻辑流（如后台 chunk 生成）
//! - 在链的不同节点共享临时变量供后续断言使用
//!
//! **不要**在生产代码中长期保留流追踪，它是调试工具，用完应清理。
//!
//! ## 核心概念
//!
//! - **流（Flow）**：一条有起止的逻辑链。流处于 `Running` 状态时节点才生效。
//! - **默认流**：handle=0 的全局共享流。快捷宏（`flow_step!` / `flow_assert!` 等）默认操作它。
//! - **命名流**：`flow_begin_named("gen", true)` 返回 `u64` handle。可跨线程传递，各自独立。
//! - **节点去重**：同一源码位置（`模块::函数:行号`）的 `flow_step!` / `flow_assert!` 在单轮流内只执行一次，避免日志爆炸。
//! - **FlowVar**：流内变量存储，支持 `f32`、`i32`、`bool`、`[f32;2]`、`[f32;3]`、`String`。
//!
//! ## 快捷 API（默认流，单线程）
//!
//! ```rust,ignore
//! vw_core::trace_log::flow_begin(true);
//! vw_core::flow_step!("move_vec={:?}", input.move_vec);
//! vw_core::flow_assert!("move_vec应非零", input.move_vec != Vec2::ZERO);
//! vw_core::flow_assert!("光标已锁定", cursor_locked, "cursor_locked={}", cursor_locked);
//! vw_core::flow_store!("joy_raw", [joy.x, joy.y]);
//! let joy = vw_core::flow_get!("joy_raw").and_then(|v| v.as_f32_array_2());
//! vw_core::trace_log::flow_end(); // 最后一个 step 后紧接 end，打印 END 标记与 PASS/FAIL 统计
//! ```
//!
//! ## 命名流 API（跨线程 / 异步）
//!
//! ```rust,ignore
//! let h = vw_core::trace_log::flow_begin_named("chunk_gen", true);
//! vw_core::flow_step_with_handle!(h, "主线程开始生成");
//!
//! let handle = h;
//! std::thread::spawn(move || {
//!     vw_core::flow_step_with_handle!(handle, "子线程处理中");
//!     vw_core::flow_store_with_handle!(handle, "height", 64i32);
//!     let v = vw_core::flow_get_with_handle!(handle, "height");
//!     vw_core::flow_assert_with_handle!(handle, "高度合法", v.as_ref().and_then(|x| x.as_i32()) == Some(64));
//!     vw_core::trace_log::flow_end_with_handle(handle);
//! });
//! ```
//!
//! ## 日志输出示例
//!
//! ```text
//! [Flow] ===== BEGIN =====
//! [Flow] vw_app::input::build:153 | [✅PASS] 摇杆活跃时move_vec应非零 | move_vec != Vec2::ZERO | move_vec=(0.15,-0.02) joy=(0.15,0.02)
//! [Flow] vw_game::camera::update:96 | [✅PASS] 摇杆输入应导致玩家位置变化 | self.position != pos_before | position_before=[...] position_after=[...]
//! [Flow] ===== END (2 PASS) =====
//! ```
//!
//! ## 关键注意事项
//!
//! 1. **end 必须紧接最后一个 step**：`flow_end()` 应放在最后一个 `flow_step!` / `flow_assert!`
//!    的**下一行**，确保两者处于同一执行路径。禁止把 `flow_end()` 放到与最后一个 step 无关的、
//!    无条件执行的位置，否则会出现"step 没走但 end 关了"或"step 走了但 end 漏了"的语义错误。
//! 2. **流不自动重置**：`flow_end()` 后流变成 `Done`，必须调用 `flow_reset()` 才能开始新一轮默认流。
//!    命名流在 `flow_end_with_handle` 后自动销毁，无需手动重置。
//! 3. **嵌套 begin 被忽略**：同一流在 `Running` 状态时再次 `flow_begin(true)` 无效。
//! 4. **断言与 step 独立去重**：`flow_step!` 和 `flow_assert!` 使用独立的 key 集合，同一行可以同时写两者。
//! 5. **性能**：全局 `Mutex<HashMap>` 保护流表，高频调用（每帧数十次）无压力，但不要在热路径（如像素级循环）中使用。
//! 6. **函数名提取**：宏通过 `std::any::type_name::<__Marker>()` 自动获取当前函数名，闭包中显示为 `{{closure}}`。
//! 7. **wasm32 限制**：`std::thread` 不可用，命名流的跨线程功能在 Web 端不适用，但默认流仍可正常使用。

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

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
        match self {
            FlowVar::F32(v) => Some(*v),
            _ => None,
        }
    }
    pub fn as_i32(&self) -> Option<i32> {
        match self {
            FlowVar::I32(v) => Some(*v),
            _ => None,
        }
    }
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            FlowVar::Bool(v) => Some(*v),
            _ => None,
        }
    }
    pub fn as_f32_array_2(&self) -> Option<[f32; 2]> {
        match self {
            FlowVar::F32Array2(v) => Some(*v),
            _ => None,
        }
    }
    pub fn as_f32_array_3(&self) -> Option<[f32; 3]> {
        match self {
            FlowVar::F32Array3(v) => Some(*v),
            _ => None,
        }
    }
    pub fn as_string(&self) -> Option<&str> {
        match self {
            FlowVar::String(v) => Some(v),
            _ => None,
        }
    }
}

impl From<f32> for FlowVar {
    fn from(v: f32) -> Self {
        FlowVar::F32(v)
    }
}
impl From<i32> for FlowVar {
    fn from(v: i32) -> Self {
        FlowVar::I32(v)
    }
}
impl From<bool> for FlowVar {
    fn from(v: bool) -> Self {
        FlowVar::Bool(v)
    }
}
impl From<[f32; 2]> for FlowVar {
    fn from(v: [f32; 2]) -> Self {
        FlowVar::F32Array2(v)
    }
}
impl From<[f32; 3]> for FlowVar {
    fn from(v: [f32; 3]) -> Self {
        FlowVar::F32Array3(v)
    }
}
impl From<String> for FlowVar {
    fn from(v: String) -> Self {
        FlowVar::String(v)
    }
}
impl From<&str> for FlowVar {
    fn from(v: &str) -> Self {
        FlowVar::String(v.to_string())
    }
}

// ------------------------------------------------------------------
// 全局流表
// ------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FlowState {
    Idle,
    Running,
    Done,
}

#[derive(Debug, Clone)]
struct Flow {
    state: FlowState,
    logged: Vec<&'static str>,
    assert_keys: Vec<&'static str>,
    pass_count: usize,
    fail_count: usize,
    vars: HashMap<&'static str, FlowVar>,
    name: Option<String>,
}

impl Flow {
    fn new() -> Self {
        Self {
            state: FlowState::Idle,
            logged: Vec::new(),
            assert_keys: Vec::new(),
            pass_count: 0,
            fail_count: 0,
            vars: HashMap::new(),
            name: None,
        }
    }
}

static FLOW_ID_COUNTER: AtomicU64 = AtomicU64::new(1);
static FLOW_TABLE: OnceLock<Mutex<HashMap<u64, Flow>>> = OnceLock::new();
const DEFAULT_FLOW_HANDLE: u64 = 0;

fn get_flow_table() -> &'static Mutex<HashMap<u64, Flow>> {
    FLOW_TABLE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn lock_table() -> std::sync::MutexGuard<'static, HashMap<u64, Flow>> {
    match get_flow_table().lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    }
}

// ------------------------------------------------------------------
// 工具函数
// ------------------------------------------------------------------

/// 从 `std::any::type_name::<__Marker>()` 的输出中提取函数名。
pub fn extract_fn_name(type_name: &str) -> &str {
    type_name.rsplit("::").nth(1).unwrap_or("?")
}

fn format_key(key: &'static str, fn_name: &str) -> String {
    match key.rfind(':') {
        Some(i) => format!("{}::{}:{}", &key[..i], fn_name, &key[i + 1..]),
        None => format!("{}::{}", key, fn_name),
    }
}

fn flow_prefix(handle: u64) -> String {
    if handle == DEFAULT_FLOW_HANDLE {
        String::new()
    } else {
        format!("#{} ", handle)
    }
}

// ------------------------------------------------------------------
// 流控制（默认流快捷 API）
// ------------------------------------------------------------------

/// 开始默认流。
/// 条件为 false 时静默跳过，后续 flow_step! 自动无输出。
pub fn flow_begin(cond: bool) {
    if !cond {
        return;
    }
    flow_begin_with_handle(DEFAULT_FLOW_HANDLE);
}

/// 创建命名流，返回全局唯一 handle。
/// 条件为 false 时返回 0，后续 flow_step_with_handle!(0, ...) 自动无输出。
/// 如果已存在同名且处于 Running 状态的流，则直接返回已有 handle，防止重复创建。
pub fn flow_begin_named(name: &str, cond: bool) -> u64 {
    if !cond {
        return 0;
    }
    let mut table = lock_table();
    // 检查是否已有同名 Running 流
    for (id, flow) in table.iter() {
        if flow.state == FlowState::Running && flow.name.as_deref() == Some(name) {
            return *id;
        }
    }
    let id = FLOW_ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    let mut flow = Flow::new();
    flow.state = FlowState::Running;
    flow.name = Some(name.to_owned());
    table.insert(id, flow);
    log::info!("[Flow#{}] ===== BEGIN ({}) =====", id, name);
    id
}

/// 开始指定 handle 的流（如果不存在则创建默认流实例）。
pub fn flow_begin_with_handle(handle: u64) {
    let mut table = lock_table();
    let flow = table.entry(handle).or_insert_with(Flow::new);
    if flow.state == FlowState::Idle {
        flow.state = FlowState::Running;
        flow.logged.clear();
        flow.assert_keys.clear();
        flow.pass_count = 0;
        flow.fail_count = 0;
        flow.vars.clear();
        let prefix = flow_prefix(handle);
        log::info!("[Flow{}] ===== BEGIN =====", prefix);
    }
}

// ------------------------------------------------------------------
// 节点输出
// ------------------------------------------------------------------

/// 默认流 step。
pub fn flow_step(key: &'static str, fn_name: &str, msg: String) {
    flow_step_with_handle(DEFAULT_FLOW_HANDLE, key, fn_name, msg);
}

/// 指定流的 step。
pub fn flow_step_with_handle(handle: u64, key: &'static str, fn_name: &str, msg: String) {
    let mut table = lock_table();
    let Some(flow) = table.get_mut(&handle) else {
        return;
    };
    if flow.state != FlowState::Running {
        return;
    }
    if !flow.logged.contains(&key) {
        let prefix = flow_prefix(handle);
        log::info!("[Flow{}] {} | {}", prefix, format_key(key, fn_name), msg);
        flow.logged.push(key);
    }
}

// ------------------------------------------------------------------
// 断言
// ------------------------------------------------------------------

/// 默认流断言。
pub fn flow_assert_impl(
    key: &'static str,
    fn_name: &str,
    desc: &'static str,
    cond: bool,
    cond_str: &'static str,
    detail: Option<String>,
) {
    flow_assert_impl_with_handle(
        DEFAULT_FLOW_HANDLE,
        key,
        fn_name,
        desc,
        cond,
        cond_str,
        detail,
    );
}

/// 指定流的断言。
pub fn flow_assert_impl_with_handle(
    handle: u64,
    key: &'static str,
    fn_name: &str,
    desc: &'static str,
    cond: bool,
    cond_str: &'static str,
    detail: Option<String>,
) {
    let mut table = lock_table();
    let Some(flow) = table.get_mut(&handle) else {
        return;
    };
    if flow.state != FlowState::Running {
        return;
    }
    if !flow.assert_keys.contains(&key) {
        let loc = format_key(key, fn_name);
        let prefix = flow_prefix(handle);
        if cond {
            if let Some(d) = detail {
                log::info!(
                    "[Flow{}] {} | [✅PASS] {} | {} | {}",
                    prefix,
                    loc,
                    desc,
                    cond_str,
                    d
                );
            } else {
                log::info!(
                    "[Flow{}] {} | [✅PASS] {} | {}",
                    prefix,
                    loc,
                    desc,
                    cond_str
                );
            }
            flow.pass_count += 1;
        } else {
            if let Some(d) = detail {
                log::error!(
                    "[Flow{}] {} | [❌FAIL] {} | {} | {}",
                    prefix,
                    loc,
                    desc,
                    cond_str,
                    d
                );
            } else {
                log::error!(
                    "[Flow{}] {} | [❌FAIL] {} | {}",
                    prefix,
                    loc,
                    desc,
                    cond_str
                );
            }
            flow.fail_count += 1;
        }
        flow.assert_keys.push(key);
    }
}

// ------------------------------------------------------------------
// 结束与重置
// ------------------------------------------------------------------

/// 结束默认流。
pub fn flow_end() {
    flow_end_with_handle(DEFAULT_FLOW_HANDLE);
}

/// 结束指定流。命名流结束后自动从表中移除。
pub fn flow_end_with_handle(handle: u64) {
    let mut table = lock_table();
    let Some(flow) = table.get_mut(&handle) else {
        return;
    };
    if flow.state != FlowState::Running {
        if handle != DEFAULT_FLOW_HANDLE {
            table.remove(&handle);
        }
        return;
    }
    flow.state = FlowState::Done;
    let pass = flow.pass_count;
    let fail = flow.fail_count;
    let prefix = flow_prefix(handle);
    if pass > 0 || fail > 0 {
        if fail == 0 {
            log::info!("[Flow{}] ===== END ({} PASS) =====", prefix, pass);
        } else {
            log::error!(
                "[Flow{}] ===== END ({} PASS, {} FAIL) =====",
                prefix,
                pass,
                fail
            );
        }
    } else {
        log::info!("[Flow{}] ===== END =====", prefix);
    }
    if handle != DEFAULT_FLOW_HANDLE {
        table.remove(&handle);
    }
}

/// 重置默认流。
pub fn flow_reset() {
    flow_reset_with_handle(DEFAULT_FLOW_HANDLE);
}

/// 重置指定流。
pub fn flow_reset_with_handle(handle: u64) {
    let mut table = lock_table();
    if let Some(flow) = table.get_mut(&handle) {
        flow.state = FlowState::Idle;
        flow.logged.clear();
        flow.assert_keys.clear();
        flow.pass_count = 0;
        flow.fail_count = 0;
        flow.vars.clear();
    }
}

// ------------------------------------------------------------------
// 变量存储
// ------------------------------------------------------------------

/// 默认流存储变量。
pub fn flow_store_impl(key: &'static str, value: FlowVar) {
    flow_store_impl_with_handle(DEFAULT_FLOW_HANDLE, key, value);
}

/// 指定流存储变量。
pub fn flow_store_impl_with_handle(handle: u64, key: &'static str, value: FlowVar) {
    let mut table = lock_table();
    let Some(flow) = table.get_mut(&handle) else {
        return;
    };
    if flow.state == FlowState::Running {
        flow.vars.insert(key, value);
    }
}

/// 读取默认流变量。
pub fn flow_get_impl(key: &str) -> Option<FlowVar> {
    flow_get_impl_with_handle(DEFAULT_FLOW_HANDLE, key)
}

/// 读取指定流变量。
pub fn flow_get_impl_with_handle(handle: u64, key: &str) -> Option<FlowVar> {
    let table = lock_table();
    table.get(&handle).and_then(|f| f.vars.get(key).cloned())
}

// ------------------------------------------------------------------
// 宏（默认流）
// ------------------------------------------------------------------

/// 自动提取函数名的 `flow_step` 宏（操作默认流）。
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

/// 断言宏（操作默认流）。支持可选调试信息。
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

/// 存储变量宏（默认流）。
#[macro_export]
macro_rules! flow_store {
    ($key:expr, $value:expr) => {
        $crate::trace_log::flow_store_impl($key, $crate::trace_log::FlowVar::from($value))
    };
}

/// 读取变量宏（默认流）。
#[macro_export]
macro_rules! flow_get {
    ($key:expr) => {
        $crate::trace_log::flow_get_impl($key)
    };
}

// ------------------------------------------------------------------
// 宏（指定流 handle）
// ------------------------------------------------------------------

/// 指定流的 `flow_step` 宏。
#[macro_export]
macro_rules! flow_step_with_handle {
    ($handle:expr, $($arg:tt)*) => {{
        struct __FlowMarker;
        let fn_name = $crate::trace_log::extract_fn_name(std::any::type_name::<__FlowMarker>());
        $crate::trace_log::flow_step_with_handle(
            $handle,
            concat!(module_path!(), ":", line!()),
            fn_name,
            format!($($arg)*),
        )
    }};
}

/// 指定流的断言宏。
#[macro_export]
macro_rules! flow_assert_with_handle {
    ($handle:expr, $desc:expr, $cond:expr) => {{
        struct __FlowMarker;
        let fn_name = $crate::trace_log::extract_fn_name(std::any::type_name::<__FlowMarker>());
        $crate::trace_log::flow_assert_impl_with_handle(
            $handle,
            concat!(module_path!(), ":", line!()),
            fn_name,
            $desc,
            $cond,
            stringify!($cond),
            None,
        )
    }};
    ($handle:expr, $desc:expr, $cond:expr, $($fmt:tt)*) => {{
        struct __FlowMarker;
        let fn_name = $crate::trace_log::extract_fn_name(std::any::type_name::<__FlowMarker>());
        $crate::trace_log::flow_assert_impl_with_handle(
            $handle,
            concat!(module_path!(), ":", line!()),
            fn_name,
            $desc,
            $cond,
            stringify!($cond),
            Some(format!($($fmt)*)),
        )
    }};
}

/// 指定流的存储变量宏。
#[macro_export]
macro_rules! flow_store_with_handle {
    ($handle:expr, $key:expr, $value:expr) => {
        $crate::trace_log::flow_store_impl_with_handle(
            $handle,
            $key,
            $crate::trace_log::FlowVar::from($value),
        )
    };
}

/// 指定流的读取变量宏。
#[macro_export]
macro_rules! flow_get_with_handle {
    ($handle:expr, $key:expr) => {
        $crate::trace_log::flow_get_impl_with_handle($handle, $key)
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
    use std::sync::Mutex;
    use std::thread;

    /// 默认流是全局共享的，并行测试会互相污染，因此所有默认流测试必须串行。
    static TEST_LOCK: Mutex<()> = Mutex::new(());

    fn reset() -> std::sync::MutexGuard<'static, ()> {
        let guard = TEST_LOCK.lock().unwrap();
        flow_reset();
        guard
    }

    #[test]
    fn test_extract_fn_name() {
        assert_eq!(extract_fn_name("crate::mod::func::__Marker"), "func");
        assert_eq!(
            extract_fn_name("crate::mod::func::{{closure}}::__Marker"),
            "{{closure}}"
        );
        assert_eq!(extract_fn_name("a::b::__Marker"), "b");
        assert_eq!(extract_fn_name("__Marker"), "?");
    }

    #[test]
    fn test_format_key() {
        assert_eq!(
            format_key("vw_app::input:153", "build"),
            "vw_app::input::build:153"
        );
        assert_eq!(format_key("vw_game:42", "update"), "vw_game::update:42");
    }

    // ---------- 默认流测试 ----------

    #[test]
    fn test_flow_prints_once() {
        let _guard = reset();
        flow_begin(true);
        flow_step("A", "test", "a".into());
        flow_step("B", "test", "b".into());
        flow_step("A", "test", "a2".into());
        flow_end();

        let table = lock_table();
        let flow = table.get(&DEFAULT_FLOW_HANDLE).unwrap();
        assert_eq!(flow.logged, vec!["A", "B"]);
        assert_eq!(flow.state, FlowState::Done);
    }

    #[test]
    fn test_flow_no_print_before_begin() {
        let _guard = reset();
        flow_step("A", "test", "a".into());
        flow_begin(true);
        flow_step("A", "test", "a".into());
        flow_end();

        let table = lock_table();
        let flow = table.get(&DEFAULT_FLOW_HANDLE).unwrap();
        assert_eq!(flow.logged, vec!["A"]);
    }

    #[test]
    fn test_flow_no_print_after_end() {
        let _guard = reset();
        flow_begin(true);
        flow_step("A", "test", "a".into());
        flow_end();
        flow_step("B", "test", "b".into());

        let table = lock_table();
        let flow = table.get(&DEFAULT_FLOW_HANDLE).unwrap();
        assert_eq!(flow.logged, vec!["A"]);
    }

    #[test]
    fn test_flow_reset_allows_new_round() {
        let _guard = reset();
        flow_begin(true);
        flow_step("A", "test", "a".into());
        flow_end();

        flow_reset();
        flow_begin(true);
        flow_step("A", "test", "a2".into());
        flow_end();

        let table = lock_table();
        let flow = table.get(&DEFAULT_FLOW_HANDLE).unwrap();
        assert_eq!(flow.logged, vec!["A"]);
    }

    #[test]
    fn test_flow_multiple_loops() {
        let _guard = reset();
        for i in 0..5 {
            if i == 2 {
                flow_begin(true);
            }
            flow_step("X", "test", format!("loop-{}", i));
            flow_step("Y", "test", format!("loop-{}", i));
            if i == 2 {
                flow_end();
            }
        }

        let table = lock_table();
        let flow = table.get(&DEFAULT_FLOW_HANDLE).unwrap();
        assert_eq!(flow.logged, vec!["X", "Y"]);
    }

    #[test]
    fn test_flow_branching() {
        let _guard = reset();
        flow_begin(true);

        let condition = true;
        if condition {
            flow_step("Branch-A", "test", "taken".into());
        } else {
            flow_step("Branch-B", "test", "not-taken".into());
        }

        flow_step("Common", "test", "always".into());
        flow_end();

        let table = lock_table();
        let flow = table.get(&DEFAULT_FLOW_HANDLE).unwrap();
        assert_eq!(flow.logged, vec!["Branch-A", "Common"]);
    }

    #[test]
    fn test_flow_nested_begin_ignored() {
        let _guard = reset();
        flow_begin(true);
        flow_step("A", "test", "a".into());
        flow_begin(true); // 嵌套 begin，应被忽略
        flow_step("B", "test", "b".into());
        flow_end();

        let table = lock_table();
        let flow = table.get(&DEFAULT_FLOW_HANDLE).unwrap();
        assert_eq!(flow.logged, vec!["A", "B"]);
        assert_eq!(flow.state, FlowState::Done);
    }

    #[test]
    fn test_flow_reset_without_end() {
        let _guard = reset();
        flow_begin(true);
        flow_step("A", "test", "a".into());

        flow_reset();
        flow_step("B", "test", "b".into());

        let table = lock_table();
        let flow = table.get(&DEFAULT_FLOW_HANDLE).unwrap();
        assert!(flow.logged.is_empty());
        assert_eq!(flow.state, FlowState::Idle);
    }

    #[test]
    fn test_flow_empty() {
        let _guard = reset();
        flow_begin(true);
        flow_end();

        let table = lock_table();
        let flow = table.get(&DEFAULT_FLOW_HANDLE).unwrap();
        assert!(flow.logged.is_empty());
        assert_eq!(flow.state, FlowState::Done);
    }

    #[test]
    fn test_flow_many_steps() {
        let _guard = reset();
        flow_begin(true);
        for i in 0..100 {
            flow_step("X", "test", format!("{}", i));
        }
        flow_end();

        let table = lock_table();
        let flow = table.get(&DEFAULT_FLOW_HANDLE).unwrap();
        assert_eq!(flow.logged, vec!["X"]);
    }

    // ---------- 多线程默认流测试 ----------

    #[test]
    fn test_default_flow_cross_thread() {
        let _guard = reset();
        flow_begin(true);
        flow_step("Main", "test", "main-thread".into());

        let handle = thread::spawn(|| {
            flow_step("Child", "test", "child-thread".into());
        });
        handle.join().unwrap();
        flow_end();

        let table = lock_table();
        let flow = table.get(&DEFAULT_FLOW_HANDLE).unwrap();
        assert!(flow.logged.contains(&"Main"));
        assert!(flow.logged.contains(&"Child"));
    }

    // ---------- 命名流测试 ----------

    #[test]
    fn test_named_flow_isolation() {
        let h1 = flow_begin_named("flow_a", true);
        let h2 = flow_begin_named("flow_b", true);

        flow_step_with_handle(h1, "A", "test", "a".into());
        flow_step_with_handle(h2, "B", "test", "b".into());

        {
            let table = lock_table();
            let f1 = table.get(&h1).unwrap();
            let f2 = table.get(&h2).unwrap();
            assert_eq!(f1.logged, vec!["A"]);
            assert_eq!(f2.logged, vec!["B"]);
        }

        flow_end_with_handle(h1);
        flow_end_with_handle(h2);

        let table = lock_table();
        assert!(!table.contains_key(&h1));
        assert!(!table.contains_key(&h2));
    }

    #[test]
    fn test_named_flow_cross_thread() {
        let h = flow_begin_named("cross", true);
        flow_step_with_handle(h, "Main", "test", "step1".into());

        let h2 = h;
        let child = thread::spawn(move || {
            flow_step_with_handle(h2, "Child", "test", "step2".into());
            flow_assert_impl_with_handle(h2, "K", "test", "跨线程断言", true, "true", None);
            flow_end_with_handle(h2);
        });
        child.join().unwrap();

        let table = lock_table();
        assert!(!table.contains_key(&h));
    }

    // ---------- 断言测试 ----------

    #[test]
    fn test_flow_assert_pass() {
        let _guard = reset();
        flow_begin(true);
        flow_assert_impl("K", "test", "条件为真", true, "true", None);
        flow_end();

        let table = lock_table();
        let flow = table.get(&DEFAULT_FLOW_HANDLE).unwrap();
        assert_eq!(flow.pass_count, 1);
        assert_eq!(flow.fail_count, 0);
    }

    #[test]
    fn test_flow_assert_fail() {
        let _guard = reset();
        flow_begin(true);
        flow_assert_impl("K", "test", "条件为假", false, "false", None);
        flow_end();

        let table = lock_table();
        let flow = table.get(&DEFAULT_FLOW_HANDLE).unwrap();
        assert_eq!(flow.pass_count, 0);
        assert_eq!(flow.fail_count, 1);
    }

    #[test]
    fn test_flow_assert_once_per_key() {
        let _guard = reset();
        flow_begin(true);
        for _ in 0..5 {
            flow_assert_impl("K", "test", "循环断言", true, "true", None);
        }
        flow_end();

        let table = lock_table();
        let flow = table.get(&DEFAULT_FLOW_HANDLE).unwrap();
        assert_eq!(flow.pass_count, 1);
    }

    #[test]
    fn test_flow_assert_no_print_outside() {
        let _guard = reset();
        flow_assert_impl("K", "test", "未开始流", true, "true", None);

        let table = lock_table();
        let flow = table.get(&DEFAULT_FLOW_HANDLE).unwrap();
        assert_eq!(flow.pass_count, 0);
        assert_eq!(flow.fail_count, 0);
    }

    #[test]
    fn test_flow_assert_independent_from_step() {
        let _guard = reset();
        flow_begin(true);
        flow_step("K", "test", "step".into());
        flow_assert_impl("K", "test", "同key断言", true, "true", None);
        flow_end();

        let table = lock_table();
        let flow = table.get(&DEFAULT_FLOW_HANDLE).unwrap();
        assert!(flow.logged.contains(&"K"));
        assert_eq!(flow.pass_count, 1);
    }

    // ---------- 存储测试 ----------

    #[test]
    fn test_flow_store_and_get() {
        let _guard = reset();
        flow_begin(true);
        flow_store_impl("joy", FlowVar::F32Array2([0.5, -0.3]));
        let v = flow_get_impl("joy");
        assert!(v.is_some());
        assert_eq!(v.unwrap().as_f32_array_2(), Some([0.5, -0.3]));
        flow_end();
    }

    #[test]
    fn test_flow_store_overwrite() {
        let _guard = reset();
        flow_begin(true);
        flow_store_impl("speed", FlowVar::F32(8.0));
        flow_store_impl("speed", FlowVar::F32(16.0));
        let v = flow_get_impl("speed");
        assert_eq!(v.unwrap().as_f32(), Some(16.0));
        flow_end();
    }

    #[test]
    fn test_flow_store_outside_flow() {
        let _guard = reset();
        flow_store_impl("x", FlowVar::I32(42));
        let v = flow_get_impl("x");
        assert!(v.is_none());
    }

    #[test]
    fn test_flow_vars_cleared_on_reset() {
        let _guard = reset();
        flow_begin(true);
        flow_store_impl("x", FlowVar::I32(42));
        flow_end();
        flow_reset();
        let v = flow_get_impl("x");
        assert!(v.is_none());
    }

    #[test]
    fn test_named_flow_store_cross_thread() {
        let h = flow_begin_named("store_test", true);
        flow_store_impl_with_handle(h, "data", FlowVar::I32(100));

        let h2 = h;
        let child = thread::spawn(move || {
            let v = flow_get_impl_with_handle(h2, "data");
            assert_eq!(v.unwrap().as_i32(), Some(100));
            flow_store_impl_with_handle(h2, "data", FlowVar::I32(200));
            flow_end_with_handle(h2);
        });
        child.join().unwrap();

        let table = lock_table();
        assert!(!table.contains_key(&h));
    }
}
