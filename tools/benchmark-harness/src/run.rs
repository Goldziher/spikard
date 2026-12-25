//! Checks an app and then puts load on it.

use std::future::Future;
use std::net::SocketAddr;
use std::time::Duration;

use crate::client::{ReceivedResponse, send};
use crate::results::{Load, Measurement, Sample};
use crate::workload::{Case, ExpectedResponse, PreparedRequest};
use crate::{Error, assertion};

/// How many requests of a workload are checked before the load.
const VERIFIED_REQUESTS: u64 = 3;
/// How many request numbers a run may choose from. The next run starts after them, however few it sent.
pub const NUMBERS_PER_RUN: u64 = 10_000;

/// A workload whose responses were as expected. Only [`verify`] makes one.
#[derive(Debug)]
pub struct VerifiedWorkload<'suite> {
    case: Case<'suite>,
    address: SocketAddr,
    first_sequence: u64,
}

impl<'suite> VerifiedWorkload<'suite> {
    #[must_use]
    pub const fn case(&self) -> Case<'suite> {
        self.case
    }

    #[must_use]
    pub const fn address(&self) -> SocketAddr {
        self.address
    }

    /// The number of the first request to send. Lower ones were used, and a cache could answer them.
    #[must_use]
    pub const fn first_sequence(&self) -> u64 {
        self.first_sequence
    }
}

/// Sends the requests of a workload and counts every response that is not the expected one.
pub trait LoadGenerator {
    /// Send requests numbered from [`VerifiedWorkload::first_sequence`] on. The numbers are below that
    /// number plus [`NUMBERS_PER_RUN`], or plus the number of requests if there are more of them.
    ///
    /// # Errors
    /// If the load cannot be generated or measured. A wrong response is not an error but counted.
    fn run(
        &self,
        workload: &VerifiedWorkload<'_>,
        load: Load,
    ) -> impl Future<Output = Result<Measurement, Error>> + Send;
}

/// Send the checks and the first requests of a workload and compare every response.
///
/// # Errors
/// [`Error::AssertionFailed`] if a response is not the expected one, or if there is none.
pub async fn verify(case: Case<'_>, address: SocketAddr) -> Result<VerifiedWorkload<'_>, Error> {
    let mut problems = Vec::new();
    for (name, request, expected) in case.checks(0)? {
        let response = send(address, request).await?;
        let differences = assertion::differences(&expected, &response)?;
        problems.extend(
            differences
                .into_iter()
                .map(|difference| format!("{name}: {difference}")),
        );
    }
    for sequence in 0..VERIFIED_REQUESTS {
        let differences = probe(case, address, case.request(sequence)?, &case.expected(sequence)?).await?;
        problems.extend(
            differences
                .into_iter()
                .map(|difference| format!("request {sequence}: {difference}")),
        );
    }
    if problems.is_empty() {
        Ok(VerifiedWorkload {
            case,
            address,
            first_sequence: VERIFIED_REQUESTS,
        })
    } else {
        Err(Error::AssertionFailed {
            workload: case.workload.id.clone(),
            problems,
        })
    }
}

/// Verify a workload, run it once to warm the app up and then `runs` times.
///
/// A load generator may not look at the bodies of the responses, so one more response is compared after
/// each run. If it is wrong or missing, the run is invalid.
///
/// # Errors
/// As for [`verify`], in which case `generator` is not called, or if a run fails.
pub async fn measure<G: LoadGenerator + Sync>(
    case: Case<'_>,
    address: SocketAddr,
    load: Load,
    runs: usize,
    generator: &G,
) -> Result<Vec<Sample>, Error> {
    let mut workload = verify(case, address).await?;
    let mut samples = Vec::with_capacity(runs);
    for run in 0..=runs {
        let mut measurement = generator.run(&workload, load).await?;
        let sequence = workload.first_sequence + measurement.request_count.max(NUMBERS_PER_RUN);
        workload.first_sequence = sequence + 1;
        let problems = match probe(case, address, case.request(sequence)?, &case.expected(sequence)?).await {
            Err(Error::Connection { message, .. }) => vec![format!("no response: {message}")],
            result => result?,
        };
        for problem in problems {
            *measurement
                .unexpected
                .entry(format!("after the run: {problem}"))
                .or_default() += 1;
        }
        let warm_up = run == 0;
        if !warm_up {
            samples.push(Sample::new(measurement));
        }
    }
    Ok(samples)
}

async fn probe(
    case: Case<'_>,
    address: SocketAddr,
    request: PreparedRequest,
    expected: &ExpectedResponse,
) -> Result<Vec<String>, Error> {
    let response = send(address, request).await?;
    let mut differences = assertion::differences(expected, &response)?;
    differences.extend(skipped_wait(case, &response));
    Ok(differences)
}

fn skipped_wait(case: Case<'_>, response: &ReceivedResponse) -> Option<String> {
    let wait = Duration::from_millis(case.route.handler.wait_ms?);
    (response.elapsed < wait).then(|| format!("answered in {:?}, expected a wait of {wait:?}", response.elapsed))
}
