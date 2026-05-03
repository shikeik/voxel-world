//! 通用单次逻辑链跟踪日志。
//!
//! 在逻辑链起点调用 `flow_begin()`，之后在链上各节点调用 `flow_step(key, msg)`，
//! 每个 key 在本轮逻辑流内只打印一次。流结束后自动锁定，不再打印。
//! 调用 `flow_reset()` 可重置状态，开始新一轮。

use std::cell::RefCell;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FlowState {
    Idle,
    Running,
    Done,
}

thread_local! {
    static FLOW_STATE: RefCell<FlowState> = RefCell::new(FlowState::Idle);
    static FLOW_LOGGED: RefCell<Vec<&'static str>> = RefCell::new(Vec::new());
    static FLOW_PASS_COUNT: RefCell<usize> = RefCell::new(0);
    static FLOW_FAIL_COUNT: RefCell<usize> = RefCell::new(0);
}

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
pub fn flow_step(key: &'static str, msg: String) {
    FLOW_STATE.with(|s| {
        if *s.borrow() != FlowState::Running {
            return;
        }
        FLOW_LOGGED.with(|logged| {
            let mut set = logged.borrow_mut();
            if !set.contains(&key) {
                log::info!("[Flow] {} | {}", key, msg);
                set.push(key);
            }
        });
    });
}

/// 自动以 `模块路径:行号` 为 key 的 `flow_step` 宏。
///
/// 用法：`vw_core::flow_step!("move_vec={:?}", input.move_vec);`
#[macro_export]
macro_rules! flow_step {
    ($($arg:tt)*) => {
        $crate::trace_log::flow_step(
            concat!(module_path!(), ":", line!()),
            format!($($arg)*),
        )
    };
}

/// 断言节点。自动以 `模块路径:行号` 为 key，验证条件并标记 [PASS] / [FAIL]。
///
/// 用法：`vw_core::flow_assert!("move_vec 应该非零", input.move_vec != glam::Vec2::ZERO);`
#[macro_export]
macro_rules! flow_assert {
    ($desc:expr, $cond:expr) => {
        $crate::trace_log::flow_assert_impl(
            concat!(module_path!(), ":", line!()),
            $desc,
            $cond,
            stringify!($cond),
        )
    };
}

/// 断言节点内部实现。
pub fn flow_assert_impl(key: &'static str, desc: &'static str, cond: bool, cond_str: &'static str) {
    FLOW_STATE.with(|s| {
        if *s.borrow() != FlowState::Running {
            return;
        }
        FLOW_LOGGED.with(|logged| {
            let mut set = logged.borrow_mut();
            if !set.contains(&key) {
                if cond {
                    log::info!("[Flow] {} | [PASS] {} | {}", key, desc, cond_str);
                    FLOW_PASS_COUNT.with(|c| *c.borrow_mut() += 1);
                } else {
                    log::error!("[Flow] {} | [FAIL] {} | {}", key, desc, cond_str);
                    FLOW_FAIL_COUNT.with(|c| *c.borrow_mut() += 1);
                }
                set.push(key);
            }
        });
    });
}

/// 结束当前逻辑流。之后所有 `flow_step` 不再输出，直到 `flow_reset()`。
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
    FLOW_PASS_COUNT.with(|c| *c.borrow_mut() = 0);
    FLOW_FAIL_COUNT.with(|c| *c.borrow_mut() = 0);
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

    fn collect_logs<F: FnOnce()>(f: F) -> Vec<String> {
        // 简单测试：不实际捕获日志，只验证状态转换和打印次数
        // 真实项目中可用 testing_logger 等 crate
        f();
        FLOW_LOGGED.with(|l| l.borrow().iter().map(|s| s.to_string()).collect())
    }

    #[test]
    fn test_flow_prints_once() {
        reset();
        flow_begin();
        flow_step("A", "a".into());
        flow_step("B", "b".into());
        flow_step("A", "a2".into()); // 重复 key，不应再打印
        flow_end();

        let logged = FLOW_LOGGED.with(|l| l.borrow().clone());
        assert_eq!(logged, vec!["A", "B"]);
        assert_eq!(FLOW_STATE.with(|s| *s.borrow()), FlowState::Done);
    }

    #[test]
    fn test_flow_no_print_before_begin() {
        reset();
        flow_step("A", "a".into()); // 未 begin，不打印
        flow_begin();
        flow_step("A", "a".into()); // begin 后才打印
        flow_end();

        let logged = FLOW_LOGGED.with(|l| l.borrow().clone());
        assert_eq!(logged, vec!["A"]);
    }

    #[test]
    fn test_flow_no_print_after_end() {
        reset();
        flow_begin();
        flow_step("A", "a".into());
        flow_end();
        flow_step("B", "b".into()); // end 后，不打印

        let logged = FLOW_LOGGED.with(|l| l.borrow().clone());
        assert_eq!(logged, vec!["A"]);
    }

    #[test]
    fn test_flow_reset_allows_new_round() {
        reset();
        flow_begin();
        flow_step("A", "a".into());
        flow_end();

        let logged1 = FLOW_LOGGED.with(|l| l.borrow().clone());
        assert_eq!(logged1, vec!["A"]);

        flow_reset();
        flow_begin();
        flow_step("A", "a2".into()); // 重置后可以再次打印
        flow_end();

        let logged2 = FLOW_LOGGED.with(|l| l.borrow().clone());
        assert_eq!(logged2, vec!["A"]); // reset 后只有第二轮的数据
    }

    #[test]
    fn test_flow_multiple_loops() {
        reset();
        for i in 0..5 {
            if i == 2 {
                flow_begin();
            }
            flow_step("X", format!("loop-{}", i));
            flow_step("Y", format!("loop-{}", i));
            if i == 2 {
                flow_end();
            }
        }

        let logged = FLOW_LOGGED.with(|l| l.borrow().clone());
        // 只有 i==2 时的 flow_step 生效
        assert_eq!(logged, vec!["X", "Y"]);
    }

    #[test]
    fn test_flow_branching() {
        reset();
        flow_begin();

        let condition = true;
        if condition {
            flow_step("Branch-A", "taken".into());
        } else {
            flow_step("Branch-B", "not-taken".into());
        }

        flow_step("Common", "always".into());
        flow_end();

        let logged = FLOW_LOGGED.with(|l| l.borrow().clone());
        assert_eq!(logged, vec!["Branch-A", "Common"]);
    }

    #[test]
    fn test_flow_nested_begin_ignored() {
        reset();
        flow_begin();
        flow_step("A", "a".into());
        flow_begin(); // 嵌套 begin，应被忽略
        flow_step("B", "b".into());
        flow_end();

        let logged = FLOW_LOGGED.with(|l| l.borrow().clone());
        assert_eq!(logged, vec!["A", "B"]);
        assert_eq!(FLOW_STATE.with(|s| *s.borrow()), FlowState::Done);
    }

    #[test]
    fn test_flow_reset_without_end() {
        reset();
        flow_begin();
        flow_step("A", "a".into());

        let logged_before = FLOW_LOGGED.with(|l| l.borrow().clone());
        assert_eq!(logged_before, vec!["A"]);

        flow_reset(); // 未 end 直接 reset
        flow_step("B", "b".into()); // 重置后状态为 Idle，不打印

        let logged_after = FLOW_LOGGED.with(|l| l.borrow().clone());
        assert!(logged_after.is_empty()); // reset 清空了记录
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
            flow_step("X", format!("{}", i)); // 同一 key，只打印一次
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
        flow_step("Main", "main-thread".into());

        let handle = thread::spawn(|| {
            // 子线程有自己的 thread_local 状态，未 begin，不应打印
            flow_step("Child", "child-thread".into());
            // 子线程独立 begin
            flow_begin();
            flow_step("Child", "child-thread".into());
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
        flow_assert!("条件为真", true);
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
        flow_assert!("条件为假", false);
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
            flow_assert!("循环断言", true); // 同一行 key，只计数一次
        }
        flow_end();

        let pass = FLOW_PASS_COUNT.with(|c| *c.borrow());
        assert_eq!(pass, 1);
    }

    #[test]
    fn test_flow_assert_no_print_outside() {
        reset();
        flow_assert!("未开始流", true); // 未 begin，不打印
        assert_eq!(FLOW_PASS_COUNT.with(|c| *c.borrow()), 0);
        assert_eq!(FLOW_FAIL_COUNT.with(|c| *c.borrow()), 0);
    }
}
