//! Actionable Windows exit-code and JVM OOM/crash diagnostics.

/// Diagnosed cause of an abnormal JVM or Minecraft process exit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CrashCause {
    JavaHeapOom,
    MetaspaceOom,
    DirectBufferOom,
    StackOverflow,
    WindowsAccessViolation,
    WindowsCppException,
    Unknown { exit_code: Option<i32> },
}

/// Human-readable triage result with a concrete next step for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TriageReport {
    pub cause: CrashCause,
    pub summary: &'static str,
    pub recommendation: &'static str,
}

/// Analyze a Windows process exit code and optional stderr/log tail.
pub fn triage_exit(exit_code: Option<i32>, log_tail: &str) -> TriageReport {
    let lower = log_tail.to_ascii_lowercase();

    if lower.contains("outofmemoryerror: java heap space") || lower.contains("gc overhead limit exceeded") {
        return TriageReport {
            cause: CrashCause::JavaHeapOom,
            summary: "Java heap exhausted (-Xmx reached).",
            recommendation: "Lower render/simulation distance by 1, reduce active scattered bots, or step up one preset (e.g., extreme-512 -> ultra-768 / swarm-1024).",
        };
    }

    if lower.contains("outofmemoryerror: metaspace") {
        return TriageReport {
            cause: CrashCause::MetaspaceOom,
            summary: "JVM Metaspace limit reached (-XX:MaxMetaspaceSize).",
            recommendation: "Increase MaxMetaspaceSize by 16-32 MB or remove optional mods.",
        };
    }

    if lower.contains("outofmemoryerror: direct buffer memory") {
        return TriageReport {
            cause: CrashCause::DirectBufferOom,
            summary: "Off-heap Direct Buffer memory limit reached (-XX:MaxDirectMemorySize).",
            recommendation: "Bump MaxDirectMemorySize by 16 MB or lower Sodium CPU render-ahead / view distance.",
        };
    }

    if lower.contains("stackoverflowerror") {
        return TriageReport {
            cause: CrashCause::StackOverflow,
            summary: "Thread stack overflowed (-Xss too tight for Fabric/worldgen).",
            recommendation: "Step thread stack size up (e.g., -Xss256k -> -Xss384k or -Xss512k).",
        };
    }

    match exit_code.map(|c| c as u32) {
        Some(0xC000_0005) => TriageReport {
            cause: CrashCause::WindowsAccessViolation,
            summary: "Windows access violation (0xC0000005) — common if a hard Job Object cap blocked mmap/GPU driver allocation.",
            recommendation: "Switch MemoryCapMode back to SoftWarn (or add +15-25% headroom), and test toggling OpenGL vs Vulkan.",
        },
        Some(0xE06D_7363) => TriageReport {
            cause: CrashCause::WindowsCppException,
            summary: "Unhandled native C++ exception (0xE06D7363) inside JVM or GPU/audio driver DLL.",
            recommendation: "Try AudioMode::Silent (disables OpenAL) or switch graphics backend (OpenGL <-> Vulkan).",
        },
        _ => TriageReport {
            cause: CrashCause::Unknown { exit_code },
            summary: "Process exited abnormally without a recognized OOM signature.",
            recommendation: "Inspect latest.log and hs_err_pid*.log inside the instance folder.",
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_heap_and_direct_buffer_oom() {
        let heap = triage_exit(Some(1), "java.lang.OutOfMemoryError: Java heap space");
        assert_eq!(heap.cause, CrashCause::JavaHeapOom);

        let direct = triage_exit(Some(1), "java.lang.OutOfMemoryError: Direct buffer memory");
        assert_eq!(direct.cause, CrashCause::DirectBufferOom);
    }

    #[test]
    fn detects_stackoverflow_and_metaspace() {
        assert_eq!(
            triage_exit(Some(1), "Exception in thread main java.lang.StackOverflowError").cause,
            CrashCause::StackOverflow
        );
        assert_eq!(
            triage_exit(Some(1), "java.lang.OutOfMemoryError: Metaspace").cause,
            CrashCause::MetaspaceOom
        );
    }

    #[test]
    fn detects_windows_access_violation() {
        let av = triage_exit(Some(0xC000_0005_u32 as i32), "");
        assert_eq!(av.cause, CrashCause::WindowsAccessViolation);
    }
}
