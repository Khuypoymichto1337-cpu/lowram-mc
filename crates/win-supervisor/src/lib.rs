//! Windows-first process supervision (Job Objects, Working Set budgets, OOM/crash triage).

pub mod job;
pub mod triage;
#[cfg(windows)]
pub mod win32;

pub use job::{BudgetStatus, JobObjectPolicy, WinJobSupervisor};
pub use triage::{CrashCause, TriageReport, triage_exit};
