//! Whole runs: reproducible, internally consistent, and fair to compare.

use supersonic_sim::config::{Lookup, Overlay, Scenario};
use supersonic_sim::engine::Sim;
use supersonic_sim::metrics::{Metrics, FALLBACK, ORIGIN, PEER};
use supersonic_sim::report;

fn small() -> Scenario {
    Scenario {
        listeners: 60,
        artists: 10,
        days: 31,
        warmup_days: 0,
        catalogue_min: 2,
        catalogue_max: 8,
        new_release_every_days: 45,
        // Enough faulty devices and small enough caches that hash
        // failures and evictions happen in a small world.
        faulty_permille: 50,
        mobile_cache_mb: 60,
        laptop_cache_mb: 200,
        ..Scenario::default()
    }
}

fn everything_on(scenario: &Scenario) -> Scenario {
    Scenario {
        overlay: Overlay::Cohort,
        hedge: 2,
        prefetch: 4,
        eviction: supersonic_core::cache::Eviction::Marginal {
            half_life: 14 * 86_400_000,
        },
        fetch_window_secs: 35,
        keep_heads: true,
        nat_aware: true,
        control_gossip: true,
        fallback_origin: true,
        cohort_min_size: 5,
        ..scenario.clone()
    }
}

fn outputs(scenario: &Scenario) -> (Metrics, String) {
    let metrics = Sim::new(scenario).run();
    let summary = report::summarize(scenario, &metrics);
    let text = [
        report::summary_csv(&summary),
        report::daily_csv(&metrics),
        report::artists_csv(&metrics),
        report::report(scenario, &summary),
    ]
    .concat();
    (metrics, text)
}

fn check_books(scenario: &Scenario, m: &Metrics) {
    // Every play is accounted for exactly once.
    assert_eq!(m.local_plays + m.network_plays + m.failed_plays, m.plays);
    assert_eq!(m.days.iter().map(|d| d.plays).sum::<u64>(), m.plays);
    assert_eq!(m.artist_plays.iter().sum::<u64>(), m.plays);
    assert!(m.paid_plays < m.plays && m.paid_plays > m.plays / 2);
    // Every byte is booked once per view.
    for kind in [PEER, ORIGIN, FALLBACK] {
        assert_eq!(
            m.days.iter().map(|d| d.bytes[kind]).sum::<u64>(),
            m.bytes[kind]
        );
        assert_eq!(
            m.artist_bytes.iter().map(|b| b[kind]).sum::<u64>(),
            m.bytes[kind]
        );
        assert_eq!(
            m.bytes_by_rendition[0][kind] + m.bytes_by_rendition[1][kind],
            m.bytes[kind]
        );
    }
    // What listener devices sent is what peers received, plus what was
    // thrown away.
    assert_eq!(
        m.uploaded.iter().sum::<u64>(),
        m.bytes[PEER] + m.wasted_bytes
    );
    assert_eq!(
        m.uploaded_by_class.iter().sum::<u64>(),
        m.uploaded.iter().sum::<u64>()
    );
    assert_eq!(
        m.origin_hours.iter().flatten().sum::<u64>(),
        m.bytes[ORIGIN]
    );
    // Every cent of every subscription goes to an artist, or is reported
    // as unallocated; under both ways of splitting.
    // Whole periods of 30 days, and the days left over pro rata.
    let per_listener = scenario.subscription_cents * (scenario.days / 30)
        + scenario.subscription_cents * (scenario.days % 30) / 30;
    let paid_in = scenario.listeners * per_listener;
    assert_eq!(
        m.earned_user_centric.iter().sum::<u64>() + m.unallocated_cents,
        paid_in
    );
    assert_eq!(
        m.earned_pro_rata.iter().sum::<u64>() + m.unallocated_cents,
        paid_in
    );
    assert_eq!(
        m.days.iter().map(|d| d.ttfa.len() as u64).sum::<u64>(),
        m.network_plays
    );
}

#[test]
fn the_same_scenario_gives_the_same_numbers() {
    let scenario = small();
    let (metrics, first) = outputs(&scenario);
    let (_, second) = outputs(&scenario);
    assert_eq!(first, second);
    check_books(&scenario, &metrics);
    assert!(metrics.plays > 5_000);
    assert!(metrics.bytes[PEER] > 0 && metrics.bytes[ORIGIN] > 0);
    assert_eq!(metrics.bytes[FALLBACK], 0);
    assert!(metrics.hash_failures > 0);
    assert!(metrics.evictions > 0);
    assert_eq!(metrics.takedowns.len(), 6);

    let (_, other_seed) = outputs(&Scenario {
        seed: 2,
        ..scenario
    });
    assert_ne!(first, other_seed);
}

/// The listeners are the same people doing the same things whatever the
/// protocol does. Otherwise a switch could look good by changing the
/// question.
#[test]
fn switches_change_the_protocol_and_not_the_listeners() {
    let scenario = small();
    let baseline = Sim::new(&scenario).run();
    let all = everything_on(&scenario);
    let changed = Sim::new(&all).run();
    check_books(&all, &changed);
    assert_eq!(baseline.plays, changed.plays);
    assert_eq!(baseline.paid_plays, changed.paid_plays);
    assert_eq!(baseline.artist_plays, changed.artist_plays);
    assert_eq!(baseline.earned_user_centric, changed.earned_user_centric);
    assert_eq!(baseline.earned_pro_rata, changed.earned_pro_rata);
    assert_eq!(
        baseline.days.iter().map(|d| d.plays).collect::<Vec<_>>(),
        changed.days.iter().map(|d| d.plays).collect::<Vec<_>>()
    );
    // And the switches did something.
    assert!(changed.bytes[FALLBACK] > 0);
    assert!(changed.prefetched_plays > 0);
    assert!(changed.wasted_bytes > baseline.wasted_bytes);
    assert!(!changed.cohort_sizes.is_empty());
    assert_ne!(baseline.bytes, changed.bytes);
}

/// With gossip, a takedown reaches the holders that are online within
/// seconds; without it they wait for their next scheduled refresh.
#[test]
fn gossip_carries_a_takedown_to_online_holders_at_once() {
    let scenario = small();
    let told_within = |m: &Metrics, limit_ms: u64| {
        let (mut told, mut all) = (0, 0);
        for takedown in &m.takedowns {
            for &(peer, online) in &takedown.holders {
                if online {
                    all += 1;
                    told += u64::from(
                        takedown
                            .learned
                            .get(&peer)
                            .is_some_and(|&at| at - takedown.at <= limit_ms),
                    );
                }
            }
        }
        (told, all)
    };
    let quiet = Sim::new(&scenario).run();
    let gossip = Sim::new(&Scenario {
        control_gossip: true,
        ..scenario.clone()
    })
    .run();
    let (told, all) = told_within(&gossip, 10_000);
    assert!(all > 0);
    assert!(told * 10 >= all * 9, "{told} of {all}");
    let (told, all) = told_within(&quiet, 10_000);
    assert!(told * 10 < all, "{told} of {all}");
}

/// Without the scheduled refresh a device serves a release for one day
/// after fetching it and then silently stops: the gap found in M2.
#[test]
fn without_the_scheduled_refresh_peers_serve_far_less() {
    let scenario = small();
    let with = Sim::new(&scenario).run();
    let without = Sim::new(&Scenario {
        refresh_hours: 0,
        ..scenario.clone()
    })
    .run();
    check_books(&scenario, &without);
    assert_eq!(without.status_requests, [0, 0]);
    assert!(with.status_requests[0] > 0);
    assert!(without.bytes[PEER] * 2 < with.bytes[PEER]);
}

/// The warm-up is simulated and then forgotten: what is reported covers
/// only the days after it, and still adds up.
#[test]
fn the_warm_up_is_not_measured() {
    let scenario = Scenario {
        warmup_days: 10,
        ..small()
    };
    let m = Sim::new(&scenario).run();
    let after = &m.days[10..];
    assert_eq!(after.iter().map(|d| d.plays).sum::<u64>(), m.plays);
    assert!(m.days[..10].iter().map(|d| d.plays).sum::<u64>() > 0);
    assert_eq!(m.local_plays + m.network_plays + m.failed_plays, m.plays);
    assert_eq!(m.artist_plays.iter().sum::<u64>(), m.plays);
    assert_eq!(
        m.release_plays.iter().map(|&p| u64::from(p)).sum::<u64>(),
        m.plays
    );
    for kind in [PEER, ORIGIN, FALLBACK] {
        assert_eq!(
            after.iter().map(|d| d.bytes[kind]).sum::<u64>(),
            m.bytes[kind]
        );
        assert_eq!(
            m.hour_bytes.iter().map(|h| h[kind]).sum::<u64>(),
            m.bytes[kind]
        );
    }
    assert_eq!(
        m.origin_hours.iter().flatten().sum::<u64>(),
        m.bytes[ORIGIN]
    );
    // Hourly samples: 21 days of them, and never more available than
    // listed.
    assert_eq!(m.hour_samples.iter().sum::<u64>(), 21 * 24);
    for release in 0..m.listed_hours.len() {
        assert!(m.listed_hours[release] <= 21 * 24);
        for bitrate in 0..2 {
            assert!(m.available_hours[release][bitrate] <= m.listed_hours[release]);
        }
    }
    // Requests with an online holder are requests.
    for request in &m.artist_requests {
        assert!(request[1] <= request[0]);
    }
}

/// The other switches each run, keep the books straight and leave the
/// listeners alone.
#[test]
fn the_other_switches_keep_the_books() {
    use supersonic_core::cache::Eviction;
    let scenario = small();
    let baseline = Sim::new(&scenario).run();
    let day = 86_400_000;
    let variants = [
        Scenario {
            overlay: Overlay::Sketch,
            sketch_epsilon: 2,
            ..scenario.clone()
        },
        Scenario {
            eviction: Eviction::KeepScore { half_life: 7 * day },
            ..scenario.clone()
        },
        Scenario {
            eviction: Eviction::Marginal { half_life: 7 * day },
            eviction_hints: false,
            keep_heads: true,
            ..scenario.clone()
        },
        Scenario {
            hedge: 3,
            hedge_after_ms: 0,
            ..scenario.clone()
        },
        Scenario {
            holder_lookup: Lookup::Tracker,
            ..scenario.clone()
        },
        Scenario {
            holder_lookup: Lookup::Origin,
            hybrid_start: true,
            ..scenario.clone()
        },
        Scenario {
            holder_lookup: Lookup::Dht,
            hybrid_start: true,
            hedge: 2,
            ..scenario.clone()
        },
        Scenario {
            holder_lookup: Lookup::Cohort,
            overlay: Overlay::Cohort,
            cohort_min_size: 5,
            ..scenario.clone()
        },
        Scenario {
            grace_hours: 72,
            refresh_hours: 24,
            ..scenario.clone()
        },
        Scenario {
            fetch_window_secs: 35,
            burst_after_secs: 30,
            ..scenario.clone()
        },
    ];
    for variant in variants {
        let m = Sim::new(&variant).run();
        check_books(&variant, &m);
        assert_eq!(baseline.artist_plays, m.artist_plays);
        assert_ne!(baseline.bytes, m.bytes);
        if variant.sketch_epsilon > 0 {
            // The estimate is noisy but not nonsense: its error is near
            // what the formula says, 0.108 at epsilon 2.
            let rms = ((m.sketch_error_squares / m.sketch_pairs) as f64).sqrt();
            assert!((80.0..140.0).contains(&rms), "{rms}");
            assert_eq!(m.sketch_disclosures, 0);
        }
        if variant.fetch_window_secs > 0 {
            let total = |m: &Metrics| m.bytes.iter().sum::<u64>();
            assert!(total(&m) < total(&baseline));
        }
    }
}

/// Artists that share an origin server: the books still balance, the
/// failed plays per artist add up to the total, the servers' figures are
/// those of their artists together, and all origin bytes come from the
/// servers there are.
#[test]
fn artists_can_share_origin_servers() {
    use supersonic_sim::engine::shared_origin;
    let scenario = Scenario {
        artists_per_origin: 4,
        holder_lookup: Lookup::Origin,
        hybrid_start: true,
        ..small()
    };
    // Ten artists, four to a server: three servers, dealt in turn.
    let servers: Vec<usize> = (0..10).map(|a| shared_origin(&scenario, 10, a)).collect();
    assert_eq!(servers, vec![0, 1, 2, 0, 1, 2, 0, 1, 2, 0]);
    let alone = Scenario {
        artists_per_origin: 1,
        ..scenario.clone()
    };
    assert_eq!(shared_origin(&alone, 10, 7), 7);

    let (metrics, text) = outputs(&scenario);
    check_books(&scenario, &metrics);
    assert_eq!(
        metrics.artist_failed.iter().sum::<u64>(),
        metrics.failed_plays
    );
    let summary = report::summarize(&scenario, &metrics);
    let value = |name: &str| {
        let found = summary.iter().find(|(key, _)| *key == name);
        found.map(|(_, value)| value.clone()).unwrap()
    };
    assert_eq!(value("origin_servers"), "3");
    assert!(text.contains("server_peak_hour_mbit_max"));
    // The same run again is the same run.
    assert_eq!(outputs(&scenario).1, text);
    // With an origin each, there are as many servers as artists.
    let (metrics, _) = outputs(&alone);
    let summary = report::summarize(&alone, &metrics);
    let servers = summary.iter().find(|(key, _)| *key == "origin_servers");
    assert_eq!(servers.unwrap().1, "10");
}
