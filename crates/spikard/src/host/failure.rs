use crate::{BodyError, HandlerError, ProblemDetails};
use spikard_core::HostException;

/// Statuses that a problem of the host may have.
const ERROR_STATUSES: std::ops::RangeInclusive<u16> = 400..=599;

/// Why a call into the host language gave no result
///
/// `HandlerError::from` turns it into the error that the server renders. The text of an exception goes to the log
/// only.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
#[cfg_attr(alef, alef(skip))]
pub enum HostFailure {
    /// The host raised an exception. The client receives a fixed 500 problem.
    #[error("the host raised an exception")]
    Exception(#[from] HostException),
    /// The request has no body in the form that the host asked for. The client receives the problem that the core
    /// gives for the same error, for example 400 for malformed JSON.
    #[error("the host cannot read the request body")]
    InvalidBody(#[from] BodyError),
    /// The host raised a problem on purpose. The client receives it as it is.
    #[error("the host raised the problem {:?}", .0.code)]
    Problem(Box<ProblemDetails>),
    /// The host dropped the call without an answer, or the process that held it has died. The client receives a
    /// fixed 500 problem.
    #[error("the host dropped the call without an answer")]
    Abandoned,
}

impl From<HostFailure> for HandlerError {
    fn from(failure: HostFailure) -> Self {
        match failure {
            HostFailure::Exception(exception) => Self::internal(exception),
            HostFailure::InvalidBody(error) => Self::from(error),
            HostFailure::Problem(problem) if ERROR_STATUSES.contains(&problem.status) => Self::Problem(problem),
            HostFailure::Problem(problem) => Self::internal(format!(
                "the host raised a problem with {}, which is not an error status",
                problem.status
            )),
            HostFailure::Abandoned => Self::internal(HostFailure::Abandoned),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ProblemCode;
    use std::error::Error;

    const MARKER: &str = "secret-marker";

    fn source_text(error: &HandlerError) -> String {
        error.source().expect("a cause").to_string()
    }

    #[test]
    fn an_exception_is_a_fixed_problem_with_its_cause_in_the_error() {
        let error = HandlerError::from(HostFailure::from(HostException {
            type_name: "KeyError".to_string(),
            message: MARKER.to_string(),
        }));

        assert!(matches!(&error, HandlerError::Internal { host_exception: Some(name), .. } if name == "KeyError"));
        assert_eq!(source_text(&error), "KeyError: secret-marker");
        let document = error.to_problem().to_json().expect("a problem document");
        assert!(
            document.contains(ProblemCode::InternalServerError.as_str()),
            "{document}"
        );
        assert!(!document.contains(MARKER), "{document}");
        assert!(!document.contains("KeyError"), "{document}");
    }

    #[test]
    fn a_dropped_call_is_a_fixed_problem() {
        let error = HandlerError::from(HostFailure::Abandoned);

        assert_eq!(error.status().as_u16(), 500);
        assert_eq!(source_text(&error), "the host dropped the call without an answer");
        assert_eq!(
            error.to_problem().detail.as_deref(),
            Some("The server failed to process the request")
        );
    }

    #[test]
    fn a_body_error_keeps_the_status_that_the_core_gives() {
        for (body_error, status) in [
            (BodyError::InvalidJson { line: 1, column: 2 }, 400),
            (BodyError::NotJson { content_type: None }, 415),
            (BodyError::NotRead, 500),
        ] {
            let error = HandlerError::from(HostFailure::from(body_error.clone()));
            assert_eq!(error.status().as_u16(), status, "{body_error}");
        }
    }

    #[test]
    fn a_problem_of_the_host_reaches_the_client() {
        let problem = ProblemDetails::not_found("no order 7");
        let error = HandlerError::from(HostFailure::Problem(Box::new(problem)));

        assert_eq!(error.status().as_u16(), 404);
        assert_eq!(error.to_problem().detail.as_deref(), Some("no order 7"));
    }

    #[test]
    fn a_problem_without_an_error_status_is_an_internal_error() {
        for status in [0, 99, 200, 399, 600] {
            let problem = ProblemDetails {
                status,
                ..ProblemDetails::not_found(MARKER)
            };
            let error = HandlerError::from(HostFailure::Problem(Box::new(problem)));

            assert_eq!(error.status().as_u16(), 500, "{status}");
            assert_ne!(error.to_problem().detail.as_deref(), Some(MARKER), "{status}");
        }
    }
}
