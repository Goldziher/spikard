//! The rate limiter and the tower layer that applies it.
//!
//! Each client address has a token bucket of its own. A client can send from many addresses, so the
//! table has a cap: at the cap, new addresses share one bucket, and a background task removes the
//! addresses whose bucket is full again.

use crate::server::client_address::TrustedProxies;
use crate::{ConfigError, Error, RateLimitConfig, RateLimitKey};
use axum::body::Body;
use axum::http::{Request, Response};
use dashmap::DashMap;
use dashmap::mapref::entry::Entry;
use futures_util::future::{Either, Ready, ready};
use governor::Quota;
use governor::clock::Clock;
use governor::middleware::NoOpMiddleware;
use governor::nanos::Nanos;
use governor::state::{InMemoryState, NotKeyed};
use std::net::IpAddr;
use std::num::NonZeroU32;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Weak};
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::time::Instant;
use tokio_util::sync::{CancellationToken, DropGuard};
use tower::{Layer, Service};

const DEFAULT_MAX_KEYS: u32 = 100_000;
/// The prune interval follows the time a bucket needs to refill, within these bounds.
const MIN_PRUNE_INTERVAL: Duration = Duration::from_secs(1);
const MAX_PRUNE_INTERVAL: Duration = Duration::from_secs(60);
/// `governor` adds the refill time to the clock in 64-bit nanoseconds without an overflow check. The
/// bound, about 146 years, leaves room for both.
const MAX_REFILL_NANOS: u128 = (u64::MAX / 4) as u128;

/// Nanoseconds since the limiter was built, on Tokio's clock, which tests can pause.
#[derive(Debug, Clone, Copy)]
struct LimiterClock {
    start: Instant,
}

impl LimiterClock {
    fn nanos(self) -> u64 {
        u64::try_from(self.start.elapsed().as_nanos()).unwrap_or(u64::MAX)
    }
}

impl Clock for LimiterClock {
    type Instant = Nanos;

    fn now(&self) -> Nanos {
        Nanos::new(self.nanos())
    }
}

type Bucket = governor::RateLimiter<NotKeyed, InMemoryState, LimiterClock, NoOpMiddleware<Nanos>>;

/// The bucket of one client address.
struct Client {
    bucket: Bucket,
    last_seen: AtomicU64,
}

/// Token buckets for one [`RateLimitConfig`].
pub(crate) struct RateLimiter {
    quota: Quota,
    /// Time that an empty bucket needs to become full.
    refill: Duration,
    key: RateLimitKey,
    max_keys: usize,
    clock: LimiterClock,
    clients: DashMap<IpAddr, Client>,
    /// Number of entries in `clients`. Taking a slot here first keeps parallel inserts under the cap.
    client_count: AtomicUsize,
    /// The bucket of all requests that have none of their own: every request with
    /// [`RateLimitKey::Global`], requests without a peer address, and new addresses at the cap.
    shared: Bucket,
    pruning: AtomicBool,
    stop: CancellationToken,
    _stop_on_drop: DropGuard,
}

impl std::fmt::Debug for RateLimiter {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RateLimiter")
            .field("quota", &self.quota)
            .field("key", &self.key)
            .field("max_keys", &self.max_keys)
            .field("key_count", &self.key_count())
            .finish_non_exhaustive()
    }
}

impl RateLimiter {
    /// Build the limiter. `field` is the path of the configuration, for error messages.
    pub(crate) fn from_config(field: &str, config: &RateLimitConfig) -> Result<Self, ConfigError> {
        let invalid = |name: &str, reason: &str| ConfigError::InvalidValue {
            field: format!("{field}.{name}"),
            reason: reason.to_string(),
        };
        let at_least_one =
            |name: &str, value: u32| NonZeroU32::new(value).ok_or_else(|| invalid(name, "must be at least 1"));

        let requests = at_least_one("requests", config.requests)?;
        let burst = config
            .burst
            .map_or(Ok(requests), |burst| at_least_one("burst", burst))?;
        let max_keys = at_least_one("max_keys", config.max_keys.unwrap_or(DEFAULT_MAX_KEYS))?;
        if config.period_ms == 0 {
            return Err(invalid("period_ms", "must be at least 1"));
        }

        let interval = Duration::from_millis(config.period_ms) / requests.get();
        let quota = Quota::with_period(interval)
            .ok_or_else(|| invalid("period_ms", "is too short for this number of requests"))?
            .allow_burst(burst);
        let refill = interval
            .as_nanos()
            .checked_mul(u128::from(burst.get()))
            .filter(|nanos| *nanos <= MAX_REFILL_NANOS)
            .and_then(|nanos| u64::try_from(nanos).ok())
            .map(Duration::from_nanos)
            .ok_or_else(|| invalid("period_ms", "is too long for this number of requests"))?;

        let clock = LimiterClock { start: Instant::now() };
        let stop = CancellationToken::new();
        Ok(Self {
            quota,
            refill,
            key: config.key,
            max_keys: usize::try_from(max_keys.get()).unwrap_or(usize::MAX),
            clock,
            clients: DashMap::new(),
            client_count: AtomicUsize::new(0),
            shared: Bucket::direct_with_clock(quota, clock),
            pruning: AtomicBool::new(false),
            _stop_on_drop: stop.clone().drop_guard(),
            stop,
        })
    }

    /// Take a token for a client address, or return how long the caller must wait for one.
    pub(crate) fn check(self: &Arc<Self>, address: Option<IpAddr>) -> Result<(), Duration> {
        let address = match self.key {
            RateLimitKey::ClientAddress => address,
            RateLimitKey::Global => None,
        };
        let Some(address) = address else {
            return self.take(&self.shared);
        };
        if let Some(client) = self.clients.get(&address) {
            return self.take_client(&client);
        }

        self.ensure_prune_task();
        match self.clients.entry(address) {
            Entry::Occupied(entry) => self.take_client(entry.get()),
            Entry::Vacant(entry) if self.reserve_slot() => {
                let client = entry.insert(Client {
                    bucket: Bucket::direct_with_clock(self.quota, self.clock),
                    last_seen: AtomicU64::new(0),
                });
                self.take_client(&client)
            }
            Entry::Vacant(_) => self.take(&self.shared),
        }
    }

    /// Number of client addresses that have a bucket.
    pub(crate) fn key_count(&self) -> usize {
        self.client_count.load(Ordering::Relaxed)
    }

    fn take_client(&self, client: &Client) -> Result<(), Duration> {
        client.last_seen.fetch_max(self.clock.nanos(), Ordering::Relaxed);
        self.take(&client.bucket)
    }

    fn take(&self, bucket: &Bucket) -> Result<(), Duration> {
        bucket
            .check()
            .map_err(|refusal| refusal.wait_time_from(self.clock.now()))
    }

    fn reserve_slot(&self) -> bool {
        self.client_count
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |count| {
                (count < self.max_keys).then_some(count + 1)
            })
            .is_ok()
    }

    /// Remove the addresses that have been idle for as long as an empty bucket needs to refill. Their
    /// bucket is full, so a new one behaves the same.
    fn prune(&self) {
        let now = self.clock.nanos();
        self.clients.retain(|_, client| {
            let idle = Duration::from_nanos(now.saturating_sub(client.last_seen.load(Ordering::Relaxed)));
            let keep = idle < self.refill;
            if !keep {
                self.client_count.fetch_sub(1, Ordering::Relaxed);
            }
            keep
        });
    }

    /// Start the prune task on the current runtime unless it is running.
    ///
    /// The first request starts it, because a router may be built before its runtime exists. The task
    /// ends when the limiter is dropped, which happens with the router. If its runtime ends first,
    /// the next new address starts the task again.
    fn ensure_prune_task(self: &Arc<Self>) {
        if self.pruning.load(Ordering::Relaxed) {
            return;
        }
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        if self.pruning.swap(true, Ordering::Relaxed) {
            return;
        }
        let running = PruneTaskRunning(Arc::downgrade(self));
        let interval = self.refill.clamp(MIN_PRUNE_INTERVAL, MAX_PRUNE_INTERVAL);
        let stop = self.stop.clone();
        runtime.spawn(async move {
            while stop.run_until_cancelled(tokio::time::sleep(interval)).await.is_some() {
                let Some(limiter) = running.limiter() else {
                    return;
                };
                limiter.prune();
            }
        });
    }
}

/// Marks the prune task as stopped when the task is dropped, for whatever reason.
struct PruneTaskRunning(Weak<RateLimiter>);

impl PruneTaskRunning {
    fn limiter(&self) -> Option<Arc<RateLimiter>> {
        self.0.upgrade()
    }
}

impl Drop for PruneTaskRunning {
    fn drop(&mut self) {
        if let Some(limiter) = self.limiter() {
            limiter.pruning.store(false, Ordering::Relaxed);
        }
    }
}

/// Tower layer that answers 429 when a request exceeds the limit. Clones share the buckets.
#[derive(Debug, Clone)]
pub(crate) struct RateLimitLayer {
    limiter: Arc<RateLimiter>,
    trusted_proxies: Arc<TrustedProxies>,
}

impl RateLimitLayer {
    /// Build the layer and its limiter. `field` is the path of the configuration.
    pub(crate) fn from_config(
        field: &str,
        config: &RateLimitConfig,
        trusted_proxies: Arc<TrustedProxies>,
    ) -> Result<Self, ConfigError> {
        Ok(Self {
            limiter: Arc::new(RateLimiter::from_config(field, config)?),
            trusted_proxies,
        })
    }
}

impl<S> Layer<S> for RateLimitLayer {
    type Service = RateLimitService<S>;

    fn layer(&self, inner: S) -> Self::Service {
        RateLimitService {
            inner,
            layer: self.clone(),
        }
    }
}

/// The service that [`RateLimitLayer`] builds.
#[derive(Debug, Clone)]
pub(crate) struct RateLimitService<S> {
    inner: S,
    layer: RateLimitLayer,
}

impl<S, B> Service<Request<B>> for RateLimitService<S>
where
    S: Service<Request<B>, Response = Response<Body>>,
{
    type Response = S::Response;
    type Error = S::Error;
    type Future = Either<S::Future, Ready<Result<S::Response, S::Error>>>;

    fn poll_ready(&mut self, context: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        self.inner.poll_ready(context)
    }

    fn call(&mut self, request: Request<B>) -> Self::Future {
        let address = self
            .layer
            .trusted_proxies
            .client_address(request.headers(), request.extensions());
        match self.layer.limiter.check(address) {
            Ok(()) => Either::Left(self.inner.call(request)),
            Err(retry_after) => Either::Right(ready(Ok(Error::RateLimited { retry_after }.into_axum()))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    fn limiter(config: &RateLimitConfig) -> Arc<RateLimiter> {
        Arc::new(RateLimiter::from_config("rate_limit", config).expect("valid configuration"))
    }

    fn address(index: u32) -> Option<IpAddr> {
        Some(Ipv4Addr::from_bits(index).into())
    }

    #[tokio::test(start_paused = true)]
    async fn a_bucket_holds_the_requests_of_one_period_and_refills_evenly() {
        let limiter = limiter(&RateLimitConfig::per_second(5));
        for _ in 0..5 {
            assert_eq!(limiter.check(address(1)), Ok(()));
        }
        assert_eq!(limiter.check(address(1)), Err(Duration::from_millis(200)));

        tokio::time::advance(Duration::from_millis(199)).await;
        assert_eq!(limiter.check(address(1)), Err(Duration::from_millis(1)));
        tokio::time::advance(Duration::from_millis(1)).await;
        assert_eq!(limiter.check(address(1)), Ok(()));
        assert!(limiter.check(address(1)).is_err());

        tokio::time::advance(Duration::from_secs(1)).await;
        let admitted = (0..10).filter(|_| limiter.check(address(1)).is_ok()).count();
        assert_eq!(admitted, 5);
    }

    #[tokio::test(start_paused = true)]
    async fn the_burst_is_independent_of_the_rate() {
        let limiter = limiter(&RateLimitConfig::per_period(60, Duration::from_secs(60)).with_burst(3));
        let admitted = (0..10).filter(|_| limiter.check(address(1)).is_ok()).count();
        assert_eq!(admitted, 3);
        assert_eq!(limiter.check(address(1)), Err(Duration::from_secs(1)));
    }

    #[tokio::test(start_paused = true)]
    async fn addresses_have_separate_buckets_unless_the_key_is_global() {
        let per_client = limiter(&RateLimitConfig::per_second(1));
        assert!(per_client.check(address(1)).is_ok());
        assert!(per_client.check(address(2)).is_ok());
        assert!(per_client.check(address(1)).is_err());
        assert_eq!(per_client.key_count(), 2);

        let global = limiter(&RateLimitConfig::per_second(1).with_key(RateLimitKey::Global));
        assert!(global.check(address(1)).is_ok());
        assert!(global.check(address(2)).is_err());
        assert_eq!(global.key_count(), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn requests_without_an_address_share_one_bucket() {
        let limiter = limiter(&RateLimitConfig::per_second(1));
        assert!(limiter.check(None).is_ok());
        assert!(limiter.check(None).is_err());
        assert_eq!(limiter.key_count(), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn the_prune_task_removes_idle_addresses_only() {
        let limiter = limiter(&RateLimitConfig::per_period(2, Duration::from_secs(10)));
        for index in 0..20 {
            assert!(limiter.check(address(index)).is_ok());
        }
        assert_eq!(limiter.key_count(), 20);

        tokio::time::sleep(Duration::from_secs(5)).await;
        assert!(limiter.check(address(0)).is_ok());
        assert_eq!(limiter.key_count(), 20);

        tokio::time::sleep(Duration::from_millis(5_500)).await;
        assert_eq!(
            limiter.key_count(),
            1,
            "only the address seen 5.5 s ago has a bucket left"
        );
        assert_eq!(limiter.clients.len(), 1);

        tokio::time::sleep(Duration::from_secs(20)).await;
        assert_eq!(limiter.key_count(), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn at_the_cap_new_addresses_share_one_bucket() {
        let limiter = limiter(&RateLimitConfig::per_second(2).with_max_keys(8));
        let admitted = (0..20).filter(|index| limiter.check(address(*index)).is_ok()).count();
        assert_eq!(limiter.key_count(), 8);
        assert_eq!(limiter.clients.len(), 8);
        assert_eq!(admitted, 8 + 2, "12 addresses beyond the cap share a bucket of 2");

        assert!(
            limiter.check(address(0)).is_ok(),
            "a known address keeps its own bucket"
        );

        tokio::time::sleep(Duration::from_millis(2_500)).await;
        assert_eq!(limiter.key_count(), 0);
        assert!(limiter.check(address(19)).is_ok());
        assert_eq!(limiter.key_count(), 1, "a pruned slot is available again");
    }

    #[test]
    fn parallel_inserts_do_not_exceed_the_cap() {
        const THREADS: u32 = 8;
        const PER_THREAD: u32 = 200;
        let limiter = limiter(&RateLimitConfig::per_second(1).with_max_keys(50));
        std::thread::scope(|scope| {
            for thread in 0..THREADS {
                let limiter = &limiter;
                scope.spawn(move || {
                    for index in 0..PER_THREAD {
                        let _ = limiter.check(address(thread * PER_THREAD + index));
                    }
                });
            }
        });
        assert_eq!(limiter.key_count(), 50);
        assert_eq!(limiter.clients.len(), 50);
    }

    #[tokio::test(start_paused = true)]
    async fn the_prune_task_ends_with_the_limiter() {
        let limiter = limiter(&RateLimitConfig::per_second(1));
        let metrics = tokio::runtime::Handle::current().metrics();
        let before = metrics.num_alive_tasks();
        assert!(limiter.check(address(1)).is_ok());
        assert!(limiter.check(address(2)).is_ok());
        assert_eq!(metrics.num_alive_tasks(), before + 1, "one task serves every address");

        drop(limiter);
        tokio::task::yield_now().await;
        assert_eq!(metrics.num_alive_tasks(), before);
    }

    #[test]
    fn the_prune_task_restarts_after_its_runtime_ends() {
        let limiter = limiter(&RateLimitConfig::per_second(1));
        for index in 0..2 {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_time()
                .build()
                .expect("runtime");
            runtime.block_on(async {
                assert!(limiter.check(address(index)).is_ok());
            });
            assert!(limiter.pruning.load(Ordering::Relaxed));
            drop(runtime);
            assert!(!limiter.pruning.load(Ordering::Relaxed));
        }
    }

    #[test]
    fn unusable_values_name_the_field() {
        let default = RateLimitConfig::default();
        for (field, config) in [
            ("requests", RateLimitConfig::per_second(0)),
            ("burst", default.clone().with_burst(0)),
            ("max_keys", default.clone().with_max_keys(0)),
            ("period_ms", RateLimitConfig::per_period(1, Duration::ZERO)),
            (
                "period_ms",
                RateLimitConfig::per_period(u32::MAX, Duration::from_millis(1)),
            ),
            ("period_ms", RateLimitConfig::per_period(1, Duration::MAX)),
        ] {
            let error = RateLimiter::from_config("rate_limit", &config).expect_err(field);
            assert!(
                error.to_string().starts_with(&format!("rate_limit.{field}: ")),
                "{config:?} gives {error}"
            );
        }
    }
}
