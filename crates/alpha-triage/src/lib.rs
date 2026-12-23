#![forbid(unsafe_code)]

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum AlphaIssueCategory {
    Correctness,
    Performance,
    Ux,
    Packaging,
    Feature,
}

impl AlphaIssueCategory {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Correctness => "correctness",
            Self::Performance => "performance",
            Self::Ux => "ux",
            Self::Packaging => "packaging",
            Self::Feature => "feature",
        }
    }

    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "correctness" => Ok(Self::Correctness),
            "performance" => Ok(Self::Performance),
            "ux" => Ok(Self::Ux),
            "packaging" => Ok(Self::Packaging),
            "feature" => Ok(Self::Feature),
            _ => Err(format!("unknown alpha issue category: {value}")),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AlphaIssueSeverity {
    Critical,
    High,
    Medium,
    Low,
}

impl AlphaIssueSeverity {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Critical => "critical",
            Self::High => "high",
            Self::Medium => "medium",
            Self::Low => "low",
        }
    }

    #[must_use]
    pub const fn is_high_priority(self) -> bool {
        matches!(self, Self::Critical | Self::High)
    }

    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "critical" => Ok(Self::Critical),
            "high" => Ok(Self::High),
            "medium" => Ok(Self::Medium),
            "low" => Ok(Self::Low),
            _ => Err(format!("unknown alpha issue severity: {value}")),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AlphaIssue {
    id: String,
    category: AlphaIssueCategory,
    severity: AlphaIssueSeverity,
    title: String,
}

impl AlphaIssue {
    pub fn new(
        id: impl Into<String>,
        category: AlphaIssueCategory,
        severity: AlphaIssueSeverity,
        title: impl Into<String>,
    ) -> Result<Self, String> {
        let id = id.into();
        let title = title.into();
        if id.trim().is_empty() {
            return Err("alpha issue id must not be empty".to_owned());
        }
        if title.trim().is_empty() {
            return Err("alpha issue title must not be empty".to_owned());
        }
        Ok(Self {
            id,
            category,
            severity,
            title,
        })
    }

    #[must_use]
    pub fn category(&self) -> AlphaIssueCategory {
        self.category
    }

    #[must_use]
    pub fn severity(&self) -> AlphaIssueSeverity {
        self.severity
    }

    #[must_use]
    pub fn blocks_v1_candidate(&self) -> bool {
        self.severity.is_high_priority()
            && matches!(
                self.category,
                AlphaIssueCategory::Correctness
                    | AlphaIssueCategory::Performance
                    | AlphaIssueCategory::Packaging
            )
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AlphaTriageReport {
    issues: Vec<AlphaIssue>,
}

impl AlphaTriageReport {
    #[must_use]
    pub fn from_issues(issues: Vec<AlphaIssue>) -> Self {
        Self { issues }
    }

    #[must_use]
    pub fn total_issues(&self) -> usize {
        self.issues.len()
    }

    #[must_use]
    pub fn count_for(&self, category: AlphaIssueCategory) -> usize {
        self.issues
            .iter()
            .filter(|issue| issue.category() == category)
            .count()
    }

    #[must_use]
    pub fn high_priority_count(&self) -> usize {
        self.issues
            .iter()
            .filter(|issue| issue.severity().is_high_priority())
            .count()
    }

    #[must_use]
    pub fn blocks_v1_candidate(&self) -> bool {
        self.issues.iter().any(AlphaIssue::blocks_v1_candidate)
    }
}
