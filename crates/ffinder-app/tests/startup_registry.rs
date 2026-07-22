#[cfg(windows)]
#[test]
fn startup_enable_disable_status_round_trip_under_test_value_name() {
    let value_name = format!("FFinderTrayTest{}", std::process::id());
    let registry = ffinder_app::startup_registry::StartupRegistry::for_value_name(&value_name);
    registry.disable().expect("clean slate");
    assert!(!registry.status().expect("status after clean"));
    registry
        .enable(r"C:\fake\ffinder.exe")
        .expect("enable writes run value");
    assert!(registry.status().expect("status after enable"));
    registry.disable().expect("disable removes run value");
    assert!(!registry.status().expect("status after disable"));
}
