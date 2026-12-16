use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Debug, Default)]
struct OperationCounters {
    clinical_reads: AtomicUsize,
    meko_calls: AtomicUsize,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OperationMetricsSnapshot {
    pub clinical_reads: usize,
    pub meko_calls: usize,
}

tokio::task_local! {
    static OPERATION_METRICS: Arc<OperationCounters>;
}

/// Runs an async operation inside an isolated task-local metrics scope.
/// Concurrent operations on other tasks cannot pollute these counts.
pub async fn scope_operation_metrics<F, T>(fut: F) -> (T, OperationMetricsSnapshot)
where
    F: Future<Output = T>,
{
    let counters = Arc::new(OperationCounters::default());
    let output = OPERATION_METRICS.scope(Arc::clone(&counters), fut).await;
    let snapshot = OperationMetricsSnapshot {
        clinical_reads: counters.clinical_reads.load(Ordering::SeqCst),
        meko_calls: counters.meko_calls.load(Ordering::SeqCst),
    };
    (output, snapshot)
}

/// Increments the active task-local clinical DB read counter, if inside a scope.
pub fn record_scoped_clinical_read() {
    let _ = OPERATION_METRICS.try_with(|c| {
        c.clinical_reads.fetch_add(1, Ordering::SeqCst);
    });
}

/// Increments the active task-local Meko provider call counter, if inside a scope.
pub fn record_scoped_meko_call() {
    let _ = OPERATION_METRICS.try_with(|c| {
        c.meko_calls.fetch_add(1, Ordering::SeqCst);
    });
}
