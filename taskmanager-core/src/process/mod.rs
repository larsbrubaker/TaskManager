//! Processes: identity, the per-sample process table, grouping and the parent/child tree.
//!
//! - [`key`] — `Pid` and `ProcessKey` (pid + start time), the identity every selection
//!   and action uses (PLAN §4.4).
//! - [`table`] — `ProcessRow` / `ProcessTable`: one row per process in a
//!   [`Snapshot`](crate::telemetry::Snapshot), lookups, top-N by CPU, Applications /
//!   Background grouping, retention of recently exited processes (PLAN §5.3) and
//!   carry-forward when a listing fails.
//! - [`tree`] — the parent/child forest the Processes page expands, and the per-table
//!   lookup index.
//! - [`kind`] — pure Application / Background heuristics over OS facts.

pub mod key;
pub mod kind;
pub mod table;
pub mod tree;

pub use key::{Pid, ProcessKey};
pub use table::{
    CpuSplit, FaultDetail, FaultKind, MemoryDetail, ProcessGroups, ProcessKind, ProcessRow,
    ProcessStatus, ProcessTable,
};
pub use tree::ProcessNode;
