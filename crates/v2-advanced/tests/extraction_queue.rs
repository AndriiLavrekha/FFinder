use ffinder_v2_advanced::{
    ExtractionQueue, ExtractionQueueConfig, ExtractionQueueDecision, ExtractionTaskId,
    ExtractorRequest,
};

#[test]
fn extraction_queue_applies_backpressure_before_runtime_work() {
    let mut queue = ExtractionQueue::new(ExtractionQueueConfig::phase11_default());

    let first = queue.enqueue(
        ExtractionTaskId::new(1),
        ExtractorRequest::new("txt", 128, 0),
    );
    assert_eq!(first, ExtractionQueueDecision::queued());
    assert_eq!(queue.queued_len(), 1);
    assert!(!queue.runtime_started());

    let mut full_queue = ExtractionQueue::new(ExtractionQueueConfig::new(1, 1));
    assert_eq!(
        full_queue.enqueue(
            ExtractionTaskId::new(10),
            ExtractorRequest::new("txt", 128, 0)
        ),
        ExtractionQueueDecision::queued()
    );
    assert_eq!(
        full_queue.enqueue(
            ExtractionTaskId::new(11),
            ExtractorRequest::new("md", 128, 0)
        ),
        ExtractionQueueDecision::rejected(vec!["queue_full"])
    );
}

#[test]
fn extraction_queue_dispatches_only_up_to_worker_limit() {
    let mut queue = ExtractionQueue::new(ExtractionQueueConfig::new(4, 1));
    assert_eq!(
        queue.enqueue(
            ExtractionTaskId::new(1),
            ExtractorRequest::new("txt", 128, 0)
        ),
        ExtractionQueueDecision::queued()
    );
    assert_eq!(
        queue.enqueue(
            ExtractionTaskId::new(2),
            ExtractorRequest::new("md", 128, 0)
        ),
        ExtractionQueueDecision::queued()
    );

    assert_eq!(queue.dispatch_next(), Some(ExtractionTaskId::new(1)));
    assert_eq!(queue.in_flight_len(), 1);
    assert_eq!(queue.dispatch_next(), None);
    assert_eq!(queue.queued_len(), 1);

    queue.complete(ExtractionTaskId::new(1));
    assert_eq!(queue.dispatch_next(), Some(ExtractionTaskId::new(2)));
}

#[test]
fn extraction_queue_cancels_queued_or_running_tasks_without_affecting_others() {
    let mut queue = ExtractionQueue::new(ExtractionQueueConfig::new(4, 2));
    assert_eq!(
        queue.enqueue(
            ExtractionTaskId::new(1),
            ExtractorRequest::new("txt", 128, 0)
        ),
        ExtractionQueueDecision::queued()
    );
    assert_eq!(
        queue.enqueue(
            ExtractionTaskId::new(2),
            ExtractorRequest::new("md", 128, 0)
        ),
        ExtractionQueueDecision::queued()
    );

    assert_eq!(queue.dispatch_next(), Some(ExtractionTaskId::new(1)));
    assert!(
        queue
            .cancel(ExtractionTaskId::new(1))
            .is_running_cancellation()
    );
    assert!(
        queue
            .cancel(ExtractionTaskId::new(2))
            .is_queued_cancellation()
    );

    assert!(queue.is_cancellation_requested(ExtractionTaskId::new(1)));
    assert!(!queue.contains(ExtractionTaskId::new(2)));
    assert_eq!(queue.queued_len(), 0);
    assert_eq!(queue.in_flight_len(), 1);
}

#[test]
fn extraction_queue_failure_isolated_to_task_and_releases_capacity() {
    let mut queue = ExtractionQueue::new(ExtractionQueueConfig::new(2, 1));
    assert_eq!(
        queue.enqueue(
            ExtractionTaskId::new(1),
            ExtractorRequest::new("txt", 128, 0)
        ),
        ExtractionQueueDecision::queued()
    );
    assert_eq!(
        queue.enqueue(
            ExtractionTaskId::new(2),
            ExtractorRequest::new("md", 128, 0)
        ),
        ExtractionQueueDecision::queued()
    );
    assert_eq!(queue.dispatch_next(), Some(ExtractionTaskId::new(1)));

    queue.fail(ExtractionTaskId::new(1), "extractor_crashed");

    assert_eq!(
        queue.failed_reasons(ExtractionTaskId::new(1)),
        Some(&["extractor_crashed"][..])
    );
    assert_eq!(queue.in_flight_len(), 0);
    assert_eq!(queue.dispatch_next(), Some(ExtractionTaskId::new(2)));
}
