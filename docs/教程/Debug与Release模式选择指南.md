# Debug 与 Release 模式选择指南

> 日常开发中 `cargo run` 和 `cargo run --release` 到底用哪个？一张表说清楚。

---

## 一句话原则

| 场景 | 命令 | 为什么 |
|------|------|--------|
| **开发、调试、频繁改代码测试** | `cargo run` | 编译快，断言全开，溢出报错，堆栈清晰 |
| **给别人用、性能测试、正式发布** | `cargo run --release` | 运行快，二进制小 |

---

## 什么时候必须用 `cargo run`（debug）

### ✅ 正在写代码，频繁修改、频繁运行
```
改一行 → cargo run → 看效果 → 改一行 → cargo run
```
debug 编译快（几秒 vs 可能几十秒），不耽误思路。

### ✅ 需要排查 bug
- `assert!` / `debug_assert!` 帮你抓问题
- 整数溢出会 **panic**（而不是 release 里静默变成 0，让你找半天）
- 堆栈跟踪带 **行号**

### ✅ 需要调试器断点
debug 有完整符号，VS Code / GDB 能正确停在源代码行上。

### ✅ 依赖 `debug_assert!` 做检查
比如你自己写了个内部不变量检查，只在 debug 跑：
```rust
debug_assert!(heap.is_valid(), "堆结构破坏了");
```

---

## 什么时候必须用 `cargo run --release`

### ✅ 让别人试玩你的游戏 / 工具
release 帧率更高、启动更快、体验更好。debug 可能卡到没法玩。

### ✅ 做性能测试、benchmark
debug 的帧率 / 耗时 **不代表真实性能**，优化被关了，内联也没有。比性能必须在 release 下比。

### ✅ 打包发布
release 二进制小很多（可能几 MB vs 几十 MB），且没有多余的调试信息暴露。

### ✅ 代码已经稳定，只想跑结果
比如最终渲染一张图、导出一份数据、跑一个长时间模拟。

---

## 实际工作中的典型节奏

```
开发阶段（90% 的时间）:
    cargo run          ← 快、安全、好调试

性能调优阶段:
    cargo run --release  ← 看真实帧率，找瓶颈

最终给别人体验 / 录演示视频:
    cargo run --release  ← 最流畅的效果
```

---

## voxel-world 项目建议

| 你在做什么 | 用哪个 |
|-----------|--------|
| 调 UI 布局、试颜色、加新面板 | `cargo run` |
| 写新系统，可能写错 | `cargo run`（溢出 panic 帮你抓 bug） |
| 测世界生成速度、渲染帧率 | `cargo run --release` |
| 录视频给朋友看 | `cargo run --release` |
| CI 自动化测试 | `cargo test`（默认 debug，测断言） |

---

## 小技巧：同时优化两种模式

```toml
# Cargo.toml
[profile.release]
debug = true      # release 也保留行号，panic 时能看到哪行
opt-level = 3

[profile.dev]
opt-level = 1     # debug 也开一点优化，编译还是快，但没那么卡
```

这样 `cargo run` 不至于太慢，`cargo run --release` 崩了也能看到行号。

---

## Debug vs Release 完整区别速查

| 维度 | Debug (`cargo run`) | Release (`cargo run --release`) |
|------|---------------------|--------------------------------|
| **编译优化** | `-C opt-level=0`（无优化） | `-C opt-level=3`（全优化） |
| **编译时间** | 快（秒级） | 慢（分钟级可能） |
| **二进制大小** | 大 | 小 |
| **`assert!`** | ✅ 检查 | ✅ 检查 |
| **`debug_assert!`** | ✅ 检查 | ❌ **被删除**（零开销） |
| **整数溢出** | ✅ **panic**（报错终止） | ❌ **wrapping**（静默回绕，如 255+1=0） |
| **调试符号** | ✅ 完整（断点、行号） | ❌ 默认 stripped（可加 `-g` 保留） |
| **尾递归优化** | ❌ 不保证 | ✅ 保证 |
| **函数内联** | ❌ 几乎不内联 | ✅ 积极内联 |

---

## 常见误区

| 误区 | 真相 |
|------|------|
| "`#[derive(Debug)]` 只在 debug 有效" | ❌ 永远有效，跟编译模式无关 |
| "release 不输出 log" | ❌ 是你没 init log 后端；release 下 `debug!()` 可能被过滤，但 `info!()` 正常 |
| "debug 太慢没法用" | ⚠️ 可以配 `opt-level = 1` 折中 |
| "release 崩了看不到行号" | ⚠️ 可以配 `debug = true` 保留符号 |
