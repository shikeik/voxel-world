//! vw-render — 渲染抽象层兼容包。
//!
//! ⚠️ 本 crate 已拆分为 `vw-render-api`（纯抽象）和 `vw-render-fyrox`（Fyrox 实现）。
//! 请直接依赖对应的子 crate。此包仅为向后兼容保留。

pub use vw_render_api::*;
