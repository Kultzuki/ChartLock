use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FactLifecycleState {
    DraftExtracted,
    PendingReview,
    Rejected,
    ApprovedQueued,
    Publishing,
    AmbiguousReconciling,
    PublishedVerified,
    VerificationFailed,
    StaleSourceChanged,
    Superseded,
}

impl FactLifecycleState {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::DraftExtracted => "draft_extracted",
            Self::PendingReview => "pending_review",
            Self::Rejected => "rejected",
            Self::ApprovedQueued => "approved_queued",
            Self::Publishing => "publishing",
            Self::AmbiguousReconciling => "ambiguous_reconciling",
            Self::PublishedVerified => "published_verified",
            Self::VerificationFailed => "verification_failed",
            Self::StaleSourceChanged => "stale_source_changed",
            Self::Superseded => "superseded",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "draft_extracted" => Some(Self::DraftExtracted),
            "pending_review" => Some(Self::PendingReview),
            "rejected" => Some(Self::Rejected),
            "approved_queued" => Some(Self::ApprovedQueued),
            "publishing" => Some(Self::Publishing),
            "ambiguous_reconciling" => Some(Self::AmbiguousReconciling),
            "published_verified" => Some(Self::PublishedVerified),
            "verification_failed" => Some(Self::VerificationFailed),
            "stale_source_changed" => Some(Self::StaleSourceChanged),
            "superseded" => Some(Self::Superseded),
            _ => None,
        }
    }

    pub fn transition(self, next: Self) -> Result<Self, InvalidTransitionError> {
        let allowed = matches!(
            (self, next),
            (Self::DraftExtracted, Self::PendingReview)
                | (Self::PendingReview, Self::Rejected)
                | (Self::PendingReview, Self::ApprovedQueued)
                | (Self::PendingReview, Self::StaleSourceChanged)
                | (Self::ApprovedQueued, Self::Publishing)
                | (Self::Publishing, Self::PublishedVerified)
                | (Self::Publishing, Self::AmbiguousReconciling)
                | (Self::Publishing, Self::VerificationFailed)
                | (Self::AmbiguousReconciling, Self::PublishedVerified)
                | (Self::AmbiguousReconciling, Self::Publishing)
                | (Self::AmbiguousReconciling, Self::VerificationFailed)
                | (Self::VerificationFailed, Self::Publishing)
                | (Self::PublishedVerified, Self::Superseded)
        );
        if allowed {
            Ok(next)
        } else {
            Err(InvalidTransitionError {
                from: self.as_str().to_string(),
                to: next.as_str().to_string(),
            })
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutboxState {
    Queued,
    Publishing,
    AmbiguousReconciling,
    PublishedVerified,
    FailedRetryable,
    FailedReviewRequired,
}

impl OutboxState {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Publishing => "publishing",
            Self::AmbiguousReconciling => "ambiguous_reconciling",
            Self::PublishedVerified => "published_verified",
            Self::FailedRetryable => "failed_retryable",
            Self::FailedReviewRequired => "failed_review_required",
        }
    }

    pub fn transition(self, next: Self) -> Result<Self, InvalidTransitionError> {
        let allowed = matches!(
            (self, next),
            (Self::Queued, Self::Publishing)
                | (Self::Publishing, Self::PublishedVerified)
                | (Self::Publishing, Self::AmbiguousReconciling)
                | (Self::Publishing, Self::FailedRetryable)
                | (Self::Publishing, Self::FailedReviewRequired)
                | (Self::AmbiguousReconciling, Self::PublishedVerified)
                | (Self::AmbiguousReconciling, Self::Publishing)
                | (Self::AmbiguousReconciling, Self::FailedReviewRequired)
                | (Self::FailedRetryable, Self::Publishing)
        );
        if allowed {
            Ok(next)
        } else {
            Err(InvalidTransitionError {
                from: self.as_str().to_string(),
                to: next.as_str().to_string(),
            })
        }
    }
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
#[error("invalid state transition from '{from}' to '{to}'")]
pub struct InvalidTransitionError {
    pub from: String,
    pub to: String,
}
