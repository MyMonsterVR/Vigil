use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;

use crate::privileged::ProcOwner;
use crate::processes::ProcKey;
use crate::wire::{Client, Request, Response, Stats, Status};

const STALE: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ExtraProc {
    pub disk: f64,
    pub net: f64,
    pub user: Option<String>,
    pub protected: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Extra {
    pub procs: HashMap<ProcKey, ExtraProc>,
    pub network: bool,
    pub cpu_temp: Option<f32>,
    pub cpu_watts: Option<f32>,
    pub status: Status,
}

#[derive(Default)]
struct Rates {
    at_ms: u64,
    counters: HashMap<ProcKey, (u64, u64)>,
    owners: HashMap<ProcKey, ProcOwner>,
}

impl Rates {
    fn apply(&mut self, stats: Stats) -> Extra {
        for owner in stats.owners {
            let key = ProcKey {
                pid: owner.pid,
                created: owner.created,
            };
            self.owners.insert(key, owner);
        }
        let seconds = (stats.at_ms.saturating_sub(self.at_ms) as f64 / 1000.0).max(0.001);
        let mut counters = HashMap::with_capacity(stats.uses.len());
        let mut procs = HashMap::with_capacity(stats.uses.len());
        for used in &stats.uses {
            let key = ProcKey {
                pid: used.pid,
                created: used.created,
            };
            let (disk, net) = *self.counters.get(&key).unwrap_or(&(used.disk, used.net));
            let owner = self.owners.get(&key);
            procs.insert(
                key,
                ExtraProc {
                    disk: (used.disk.saturating_sub(disk) as f64 / seconds).round(),
                    net: (used.net.saturating_sub(net) as f64 / seconds).round(),
                    user: owner.and_then(|o| o.user.clone()),
                    protected: owner.is_some_and(|o| o.protected),
                },
            );
            counters.insert(key, (used.disk, used.net));
        }
        self.owners.retain(|key, _| counters.contains_key(key));
        self.counters = counters;
        self.at_ms = stats.at_ms;
        Extra {
            procs,
            network: stats.network,
            cpu_temp: stats.cpu_temp,
            cpu_watts: stats.cpu_watts,
            status: stats.status,
        }
    }
}

type Latest = Option<(Instant, Arc<Extra>)>;

#[derive(Clone, Default)]
pub struct Feed(Arc<Mutex<Latest>>);

impl Feed {
    pub fn start() -> Self {
        let feed = Self::default();
        let out = feed.clone();
        _ = std::thread::Builder::new()
            .name("helper-feed".into())
            .spawn(move || {
                loop {
                    if let Ok(client) = Client::connect() {
                        out.follow(client);
                        *out.0.lock() = None;
                    }
                    std::thread::sleep(Duration::from_secs(2));
                }
            });
        feed
    }

    fn follow(&self, mut client: Client) {
        let mut rates = Rates::default();
        let mut next = Instant::now();
        while let Ok(Response::Stats(stats)) = client.ask(&Request::Stats) {
            let first = rates.at_ms == 0;
            let extra = rates.apply(*stats);
            if !first {
                *self.0.lock() = Some((Instant::now(), Arc::new(extra)));
            }
            next = (next + Duration::from_secs(1)).max(Instant::now());
            std::thread::sleep(next.saturating_duration_since(Instant::now()));
        }
    }

    pub fn latest(&self) -> Option<Arc<Extra>> {
        self.0
            .lock()
            .as_ref()
            .filter(|(at, _)| at.elapsed() < STALE)
            .map(|(_, extra)| extra.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::privileged::ProcUse;

    #[test]
    fn turns_counters_into_rates_and_keeps_owners() {
        let key = ProcKey { pid: 5, created: 9 };
        let stats = |at_ms, disk, net, owners| Stats {
            at_ms,
            uses: vec![ProcUse {
                pid: 5,
                created: 9,
                disk,
                net,
            }],
            owners,
            network: true,
            ..Default::default()
        };
        let owner = ProcOwner {
            pid: 5,
            created: 9,
            user: Some("SYSTEM".into()),
            protected: true,
        };
        let mut rates = Rates::default();
        let first = rates.apply(stats(10_000, 5000, 700, vec![owner]));
        assert_eq!((first.procs[&key].disk, first.procs[&key].net), (0.0, 0.0));
        let second = rates.apply(stats(12_000, 9000, 900, vec![]));
        assert_eq!(
            second.procs[&key],
            ExtraProc {
                disk: 2000.0,
                net: 100.0,
                user: Some("SYSTEM".into()),
                protected: true
            }
        );
    }
}
