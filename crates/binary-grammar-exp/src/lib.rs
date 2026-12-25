//! # binary-grammar-exp
//!
//! 最小可执行实验：在"只有节点 + 无标签、无属性、仅有方向的二元边"的硬约束下
//! （[`binary_core::Graph`] 的 `W=(N,B)`），给出一个**无歧义、可机器校验**的
//! 最小结构语法，并用 ≥100 条混合事实验证。
//!
//! 语法分层（全部由可复用节点 + 局部形状表达，不引入有类型边）：
//!
//! 1. **层0**：`binary-core` 的节点与有向二元边，别无他物。
//! 2. **层1（结构词汇）**：复用 `binary-pattern` 内核的角色/标记节点
//!    （ROLE_SUBJECT、MARKER_STATEMENT …），外加本实验保留节点
//!    [`grammar::ROLE_PLACE`] 与元谓词（[`grammar::META_NEGATES`] 等）。
//!    它们是普通节点，存储层无法区分于 `#183`。
//! 3. **层2（事实形状）**：一个事实 = 一个事实节点 + 若干绑定节点：
//!    `stmt→b, b→role, b→value`。主语/谓词/宾语各恰一条；时间/地点至多一条；
//!    条件、来源、取代为多条。否定 = 谓词的否定形节点 + `META_NEGATES` 元声明。
//! 4. **层3（元声明）**：谓词的性质（对称/传递/单值/别名/否定）本身是普通事实
//!    `(P, META_*, …)`，推理机只按已声明性质推导 —— 没声明就没有推理。
//!
//! 歧义审查结论与取舍见 `docs/decision/edge-grammar-experiment.md`。

#![forbid(unsafe_code)]

pub mod grammar;
pub mod persist;
pub mod semantics;
pub mod verify;
pub mod wml;

pub mod compiler;
pub mod collections;
pub mod app;

pub mod editor;

pub mod packages;

pub mod native_package;
#[cfg(all(target_arch="aarch64",any(target_os="macos",target_os="linux")))]
pub mod native_compiler;
#[doc(hidden)]
pub mod native_image;
pub mod macho_exit;

/// Bounded byte transfers for the stage-0 trusted host.
pub mod host_io;

/// Explicit compiler distribution construction.
pub mod bootstrap;

/// Bounded, explicitly scoped graph transaction adapter.
pub mod graph_io;

/// Scoped semantic node-reference operations.
pub mod reference_io;

/// Graph-derived typed property access.
pub mod typed_reference_io;

// Bounded graph-native immutable value identity experiment; not yet an App capability.
mod value_domain;
