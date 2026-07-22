#[cfg(windows)]
#[test]
fn second_instance_detects_first_and_can_signal_show_hud() {
    let name = format!(
        "ffinder-test-instance-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("system time after epoch")
            .as_nanos()
    );
    let first =
        ffinder_app::single_instance::SingleInstance::acquire(&name).expect("first acquires");
    assert!(first.is_primary());

    let second =
        ffinder_app::single_instance::SingleInstance::acquire(&name).expect("second acquires");
    assert!(!second.is_primary());

    second.signal_show_hud().expect("second signals show");
    assert!(first.take_show_hud_signal(std::time::Duration::from_secs(2)));

    // No further signal pending: the auto-reset event consumed the pulse.
    assert!(!first.take_show_hud_signal(std::time::Duration::from_millis(50)));

    // Dropping the primary releases the name for a fresh primary.
    drop(first);
    drop(second);
    let fresh =
        ffinder_app::single_instance::SingleInstance::acquire(&name).expect("fresh acquires");
    assert!(fresh.is_primary());
}
