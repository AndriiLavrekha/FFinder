use ffinder_v2_advanced::{
    AdvancedIndexMigrationPlan, AdvancedIndexMigrationPlanner, AdvancedIndexSchemaVersion,
};

#[test]
fn advanced_index_migration_uses_existing_schema_when_versions_match() {
    let planner = AdvancedIndexMigrationPlanner::phase11_default();

    assert_eq!(
        planner.plan(
            AdvancedIndexSchemaVersion::new(1),
            AdvancedIndexSchemaVersion::new(1),
            false,
        ),
        AdvancedIndexMigrationPlan::use_existing()
    );
}

#[test]
fn advanced_index_migration_allows_known_contiguous_steps() {
    let planner = AdvancedIndexMigrationPlanner::phase11_default()
        .with_step(
            AdvancedIndexSchemaVersion::new(1),
            AdvancedIndexSchemaVersion::new(2),
        )
        .with_step(
            AdvancedIndexSchemaVersion::new(2),
            AdvancedIndexSchemaVersion::new(3),
        );

    assert_eq!(
        planner.plan(
            AdvancedIndexSchemaVersion::new(1),
            AdvancedIndexSchemaVersion::new(3),
            false,
        ),
        AdvancedIndexMigrationPlan::migrate(vec![
            AdvancedIndexSchemaVersion::new(2),
            AdvancedIndexSchemaVersion::new(3),
        ])
    );
}

#[test]
fn advanced_index_migration_rebuilds_when_steps_are_missing_or_opt_in_changed() {
    let planner = AdvancedIndexMigrationPlanner::phase11_default().with_step(
        AdvancedIndexSchemaVersion::new(1),
        AdvancedIndexSchemaVersion::new(2),
    );

    assert_eq!(
        planner.plan(
            AdvancedIndexSchemaVersion::new(1),
            AdvancedIndexSchemaVersion::new(3),
            false,
        ),
        AdvancedIndexMigrationPlan::rebuild_required("migration_step_missing")
    );
    assert_eq!(
        planner.plan(
            AdvancedIndexSchemaVersion::new(2),
            AdvancedIndexSchemaVersion::new(2),
            true,
        ),
        AdvancedIndexMigrationPlan::rebuild_required("advanced_opt_in_changed")
    );
}
