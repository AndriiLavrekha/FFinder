use ffinder_v2_advanced::{
    HashCandidate, HashDigest, HashQueue, HashQueueConfig, HashQueueDecision, HashTaskId,
};

#[test]
fn hash_queue_rejects_oversized_candidates_and_queue_byte_budget() {
    let mut queue = HashQueue::new(HashQueueConfig::new(2, 1, 1024, 1500));

    assert_eq!(
        queue.enqueue(HashTaskId::new(1), HashCandidate::new("a.txt", 1024)),
        HashQueueDecision::queued()
    );
    assert_eq!(
        queue.enqueue(
            HashTaskId::new(2),
            HashCandidate::new("too-large.bin", 1025)
        ),
        HashQueueDecision::rejected(vec!["file_too_large"])
    );
    assert_eq!(
        queue.enqueue(HashTaskId::new(3), HashCandidate::new("budget.bin", 600)),
        HashQueueDecision::rejected(vec!["queue_byte_budget_exceeded"])
    );
    assert!(!queue.runtime_started());
}

#[test]
fn hash_queue_dispatch_respects_worker_and_byte_budgets() {
    let mut queue = HashQueue::new(HashQueueConfig::new(4, 1, 4096, 8192));
    assert_eq!(
        queue.enqueue(HashTaskId::new(1), HashCandidate::new("large.bin", 2048)),
        HashQueueDecision::queued()
    );
    assert_eq!(
        queue.enqueue(HashTaskId::new(2), HashCandidate::new("small.bin", 512)),
        HashQueueDecision::queued()
    );

    assert_eq!(queue.dispatch_next_with_budget(1024), None);
    assert_eq!(
        queue.dispatch_next_with_budget(2048),
        Some(HashTaskId::new(1))
    );
    assert_eq!(queue.dispatch_next_with_budget(4096), None);

    queue.complete(HashTaskId::new(1), HashDigest::new("sha256:first"));
    assert_eq!(
        queue.dispatch_next_with_budget(512),
        Some(HashTaskId::new(2))
    );
}

#[test]
fn hash_queue_cancels_queued_or_running_tasks_without_affecting_others() {
    let mut queue = HashQueue::new(HashQueueConfig::new(4, 2, 4096, 8192));
    assert_eq!(
        queue.enqueue(HashTaskId::new(1), HashCandidate::new("run.bin", 512)),
        HashQueueDecision::queued()
    );
    assert_eq!(
        queue.enqueue(HashTaskId::new(2), HashCandidate::new("queued.bin", 512)),
        HashQueueDecision::queued()
    );

    assert_eq!(
        queue.dispatch_next_with_budget(512),
        Some(HashTaskId::new(1))
    );
    assert!(queue.cancel(HashTaskId::new(1)).is_running_cancellation());
    assert!(queue.cancel(HashTaskId::new(2)).is_queued_cancellation());

    assert!(queue.is_cancellation_requested(HashTaskId::new(1)));
    assert!(!queue.contains(HashTaskId::new(2)));
    assert_eq!(queue.queued_len(), 0);
    assert_eq!(queue.in_flight_len(), 1);
}

#[test]
fn hash_queue_records_duplicate_groups_and_isolates_failures() {
    let mut queue = HashQueue::new(HashQueueConfig::new(4, 1, 4096, 8192));
    assert_eq!(
        queue.enqueue(HashTaskId::new(1), HashCandidate::new("a.bin", 512)),
        HashQueueDecision::queued()
    );
    assert_eq!(
        queue.enqueue(HashTaskId::new(2), HashCandidate::new("b.bin", 512)),
        HashQueueDecision::queued()
    );
    assert_eq!(
        queue.enqueue(HashTaskId::new(3), HashCandidate::new("bad.bin", 512)),
        HashQueueDecision::queued()
    );

    assert_eq!(
        queue.dispatch_next_with_budget(512),
        Some(HashTaskId::new(1))
    );
    queue.complete(HashTaskId::new(1), HashDigest::new("sha256:same"));
    assert_eq!(
        queue.dispatch_next_with_budget(512),
        Some(HashTaskId::new(2))
    );
    queue.complete(HashTaskId::new(2), HashDigest::new("sha256:same"));
    assert_eq!(
        queue.dispatch_next_with_budget(512),
        Some(HashTaskId::new(3))
    );
    queue.fail(HashTaskId::new(3), "hash_read_failed");

    assert_eq!(
        queue.duplicate_groups(),
        vec![vec![HashTaskId::new(1), HashTaskId::new(2)]]
    );
    assert_eq!(
        queue.failed_reasons(HashTaskId::new(3)),
        Some(&["hash_read_failed"][..])
    );
    assert_eq!(queue.in_flight_len(), 0);
}
