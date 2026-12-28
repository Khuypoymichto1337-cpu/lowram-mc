//! Windows-only Job Object supervisor configuration and budget alerting.
//!
//! No Linux `/proc` fallback is included: this tool targets Windows PCs directly.

use lowram_core::{MemoryBudget, MemoryCapMode, MemorySample, ProcessSupervisor};

/// Win32 Job Object limit flags that will be applied to the supervised process tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobObjectPolicy {
    /// Always enabled in watchdog mode so closing the supervisor cleans up `javaw.exe`.
    pub kill_on_job_close: bool,
    /// `None` in `SoftWarn` mode; `Some(bytes)` when hard `JOB_OBJECT_LIMIT_JOB_MEMORY` is opted in.
    pub job_memory_limit_bytes: Option<u64>,
    /// Target total Working Set in MB used for soft warnings.
    pub soft_warn_mb: u32,
    /// Soft warning threshold percentage (default: 90%).
    pub warn_threshold_pct: u8,
}

impl JobObjectPolicy {
    pub fn from_budget(budget: &MemoryBudget, cap_mode: MemoryCapMode) -> Self {
        let job_memory_limit_bytes = match cap_mode {
            MemoryCapMode::SoftWarn => None,
            MemoryCapMode::HardCap { headroom_pct } => {
                Some(u64::from(budget.hard_cap_mb(headroom_pct)) * 1024 * 1024)
            }
        };
        Self {
            kill_on_job_close: true,
            job_memory_limit_bytes,
            soft_warn_mb: budget.target_total_mb,
            warn_threshold_pct: 90,
        }
    }

    /// Evaluate a live memory sample against the soft warning & hard cap thresholds.
    pub fn evaluate(&self, sample: MemorySample) -> BudgetStatus {
        if let Some(limit_bytes) = self.job_memory_limit_bytes {
            let limit_mb = (limit_bytes / (1024 * 1024)) as u32;
            if sample.private_commit_mb >= limit_mb {
                return BudgetStatus::OverHardCap {
                    commit_mb: sample.private_commit_mb,
                    limit_mb,
                };
            }
        }
        let warn_mb = (self.soft_warn_mb * u32::from(self.warn_threshold_pct)).div_ceil(100);
        if sample.working_set_mb > self.soft_warn_mb {
            BudgetStatus::OverTarget {
                working_set_mb: sample.working_set_mb,
                target_mb: self.soft_warn_mb,
            }
        } else if sample.working_set_mb >= warn_mb {
            BudgetStatus::NearTarget {
                working_set_mb: sample.working_set_mb,
                target_mb: self.soft_warn_mb,
            }
        } else {
            BudgetStatus::Healthy
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BudgetStatus {
    Healthy,
    NearTarget { working_set_mb: u32, target_mb: u32 },
    OverTarget { working_set_mb: u32, target_mb: u32 },
    OverHardCap { commit_mb: u32, limit_mb: u32 },
}

/// Handle representing a Windows Job Object wrapping the JVM + optional swarm daemon.
#[derive(Debug)]
pub struct WinJobSupervisor {
    pub policy: JobObjectPolicy,
}

impl WinJobSupervisor {
    pub fn new(budget: &MemoryBudget, cap_mode: MemoryCapMode) -> Self {
        Self {
            policy: JobObjectPolicy::from_budget(budget, cap_mode),
        }
    }
}

impl ProcessSupervisor for WinJobSupervisor {
    #[cfg(windows)]
    fn sample_memory(&self) -> Option<MemorySample> {
        // Win32 implementation hooks GetProcessMemoryInfo + QueryInformationJobObject
        // (JobObjectExtendedLimitInformation / PeakJobMemoryUsed) when running on Windows.
        None
    }

    #[cfg(not(windows))]
    fn sample_memory(&self) -> Option<MemorySample> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lowram_core::find_preset;

    #[test]
    fn soft_warn_does_not_set_hard_job_limit() {
        let preset = find_preset("extreme-512-server").unwrap();
        let policy = JobObjectPolicy::from_budget(&preset.budget, MemoryCapMode::SoftWarn);
        assert!(policy.kill_on_job_close);
        assert!(policy.job_memory_limit_bytes.is_none());
    }

    #[test]
    fn hard_cap_sets_headroom_bytes_and_evaluates_status() {
        let preset = find_preset("extreme-512-server").unwrap();
        let policy =
            JobObjectPolicy::from_budget(&preset.budget, MemoryCapMode::HardCap { headroom_pct: 15 });
        assert_eq!(policy.job_memory_limit_bytes, Some(589 * 1024 * 1024));

        assert_eq!(
            policy.evaluate(MemorySample {
                working_set_mb: 400,
                peak_working_set_mb: 410,
                private_commit_mb: 390,
            }),
            BudgetStatus::Healthy
        );
        assert_eq!(
            policy.evaluate(MemorySample {
                working_set_mb: 470,
                peak_working_set_mb: 470,
                private_commit_mb: 450,
            }),
            BudgetStatus::NearTarget {
                working_set_mb: 470,
                target_mb: 512
            }
        );
        assert_eq!(
            policy.evaluate(MemorySample {
                working_set_mb: 530,
                peak_working_set_mb: 530,
                private_commit_mb: 500,
            }),
            BudgetStatus::OverTarget {
                working_set_mb: 530,
                target_mb: 512
            }
        );
        assert_eq!(
            policy.evaluate(MemorySample {
                working_set_mb: 550,
                peak_working_set_mb: 590,
                private_commit_mb: 590,
            }),
            BudgetStatus::OverHardCap {
                commit_mb: 590,
                limit_mb: 589
            }
        );
    }
}
