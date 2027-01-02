//! Deterministic V1 regression gate scaffolding for FFinder.

#![forbid(unsafe_code)]

use ffinder_query_engine::{
    QueryBenchmarkReport, v1_query_benchmark_reports, v1_regex_benchmark_reports,
};
use ffinder_user_profile::{
    Bookmark, FileListEntry, FileListExport, SavedFilter, UserProfile, UserProfileSettings,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct V1RegressionSuiteReport {
    gates: Vec<RegressionGateReport>,
}

impl V1RegressionSuiteReport {
    #[must_use]
    pub fn new(gates: Vec<RegressionGateReport>) -> Self {
        Self { gates }
    }

    #[must_use]
    pub fn all_passed(&self) -> bool {
        self.gates.iter().all(RegressionGateReport::passed)
    }

    #[must_use]
    pub fn gates(&self) -> &[RegressionGateReport] {
        &self.gates
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RegressionGateReport {
    name: &'static str,
    passed: bool,
    detail: String,
}

impl RegressionGateReport {
    #[must_use]
    pub fn new(name: &'static str, passed: bool, detail: impl Into<String>) -> Self {
        Self {
            name,
            passed,
            detail: detail.into(),
        }
    }

    #[must_use]
    pub fn name(&self) -> &'static str {
        self.name
    }

    #[must_use]
    pub const fn passed(&self) -> bool {
        self.passed
    }

    #[must_use]
    pub fn detail(&self) -> &str {
        &self.detail
    }
}

#[must_use]
pub fn run_v1_regression_suite() -> V1RegressionSuiteReport {
    V1RegressionSuiteReport::new(vec![
        budget_gate("query-budget", v1_query_benchmark_reports()),
        budget_gate("regex-budget", v1_regex_benchmark_reports()),
        profile_format_roundtrip_gate(),
        file_list_format_roundtrip_gate(),
    ])
}

fn budget_gate(name: &'static str, reports: Vec<QueryBenchmarkReport>) -> RegressionGateReport {
    let passed = !reports.is_empty() && reports.iter().all(QueryBenchmarkReport::within_budget);
    let detail = reports
        .iter()
        .map(|report| {
            format!(
                "{} {} {}/{}",
                report.corpus,
                report.sample_query,
                report.evaluated_documents,
                report.max_evaluated_documents
            )
        })
        .collect::<Vec<_>>()
        .join("; ");
    RegressionGateReport::new(name, passed, detail)
}

fn profile_format_roundtrip_gate() -> RegressionGateReport {
    let mut profile = UserProfile::new(UserProfileSettings::history_enabled(4));
    profile.record_search("file ext:rs");
    profile.record_run("D:/Projects/FFinder/Cargo.toml");
    profile.add_saved_filter(SavedFilter::new("Rust sources", "ext:rs path:src"));
    profile.add_bookmark(Bookmark::new("Workspace", "D:/Projects/FFinder"));

    let encoded = profile.to_project_text();
    let decoded = UserProfile::from_project_text(&encoded);
    RegressionGateReport::new(
        "profile-format-roundtrip",
        decoded.as_ref() == Ok(&profile),
        "profile schema v1 roundtrip with history, saved filter, and bookmark",
    )
}

fn file_list_format_roundtrip_gate() -> RegressionGateReport {
    let export = FileListExport::new()
        .with_entry(FileListEntry::new(
            "D:/Projects/FFinder/Cargo.toml",
            "manual",
        ))
        .with_entry(FileListEntry::new(
            "D:/Projects/FFinder/src/main.rs",
            "manual",
        ));
    let encoded = export.to_project_text();
    let decoded = FileListExport::from_project_text(&encoded);
    RegressionGateReport::new(
        "file-list-format-roundtrip",
        decoded.as_ref() == Ok(&export),
        "file-list schema v1 roundtrip with two entries",
    )
}
