//! Turning what was measured into a CSV and a short report.

use crate::config::Scenario;
use crate::metrics::{gini_permille, percentile, share, Metrics, FALLBACK, ORIGIN, PEER};
use crate::world::{ln, HOUR, MINUTE};

/// The headline numbers of a run, as (name, value) pairs in a fixed order.
pub type Summary = Vec<(&'static str, String)>;

fn megabytes(bytes: u64) -> String {
    format!("{}", bytes / 1_000_000)
}

fn permille(value: u64) -> String {
    format!("0.{value:03}")
}

/// Peak hourly rate in Mbit/s, one decimal.
fn mbit(bytes_in_an_hour: u64) -> String {
    let tenths = bytes_in_an_hour * 8 / 3600 / 100_000;
    format!("{}.{}", tenths / 10, tenths % 10)
}

/// The headline numbers.
pub fn summarize(scenario: &Scenario, m: &Metrics) -> Summary {
    let mut out: Summary = Vec::new();
    let mut put = |name: &'static str, value: String| out.push((name, value));
    let total: u64 = m.bytes.iter().sum();
    let days = m.days.len();
    let warmup = (scenario.warmup_days as usize).min(days);
    let last = &m.days[days.saturating_sub(30)..];
    let last_bytes = |kind: usize| last.iter().map(|day| day.bytes[kind]).sum::<u64>();
    let last_total = last_bytes(PEER) + last_bytes(ORIGIN) + last_bytes(FALLBACK);

    put("days_measured", (days - warmup).to_string());
    put("events", m.events.to_string());
    put("plays", m.plays.to_string());
    put(
        "plays_already_on_device_percent",
        share(m.local_plays, m.plays),
    );
    put("plays_needing_network", m.network_plays.to_string());
    put("plays_failed", m.failed_plays.to_string());
    put("plays_failed_percent", share(m.failed_plays, m.plays));
    put("peer_served_percent", share(m.bytes[PEER], total));
    put(
        "peer_served_percent_last_30_days",
        share(last_bytes(PEER), last_total),
    );
    put("origin_served_percent", share(m.bytes[ORIGIN], total));
    put("fallback_served_percent", share(m.bytes[FALLBACK], total));
    // Phones on mobile data fetch the 64 kbit/s rendition; everyone else
    // the 128 kbit/s one. Only a device that fetched a rendition holds it.
    let low = m.bytes_by_rendition[0];
    let high = m.bytes_by_rendition[1];
    put(
        "share_of_bytes_at_64k_percent",
        share(low.iter().sum(), total),
    );
    put(
        "peer_served_percent_at_64k",
        share(low[PEER], low.iter().sum()),
    );
    put(
        "peer_served_percent_at_128k",
        share(high[PEER], high.iter().sum()),
    );
    put(
        "relayed_share_of_peer_traffic_percent",
        share(m.relayed_bytes, m.bytes[PEER]),
    );
    let first: u64 = m.first_from.iter().sum();
    put(
        "first_audio_from_a_peer_percent",
        share(m.first_from[PEER], first),
    );
    put(
        "plays_with_start_fetched_ahead_percent",
        share(m.prefetched_plays, m.network_plays),
    );

    let mut network: Vec<u32> = m.days[warmup..]
        .iter()
        .flat_map(|day| day.ttfa.iter().copied())
        .collect();
    network.sort_unstable();
    put("ttfa_ms_p50", percentile(&network, 50).to_string());
    put("ttfa_ms_p95", percentile(&network, 95).to_string());
    put("ttfa_ms_p99", percentile(&network, 99).to_string());
    // Every play, counting those already on the device as immediate.
    let mut all = vec![0u32; m.local_plays as usize];
    all.extend_from_slice(&network);
    put("ttfa_all_plays_ms_p50", percentile(&all, 50).to_string());
    put("ttfa_all_plays_ms_p95", percentile(&all, 95).to_string());
    put("ttfa_all_plays_ms_p99", percentile(&all, 99).to_string());

    put(
        "gini_artist_earnings",
        permille(gini_permille(&m.earned_user_centric)),
    );
    put(
        "gini_artist_earnings_if_pooled",
        permille(gini_permille(&m.earned_pro_rata)),
    );
    put("gini_serving_load", permille(gini_permille(&m.uploaded)));
    let uploaded: u64 = m.uploaded_by_class.iter().sum();
    put(
        "upload_by_phones_percent",
        share(m.uploaded_by_class[0], uploaded),
    );
    put(
        "upload_by_laptops_percent",
        share(m.uploaded_by_class[1], uploaded),
    );
    put(
        "upload_by_supporters_percent",
        share(m.uploaded_by_class[2], uploaded),
    );
    put("hash_failures", m.hash_failures.to_string());
    put("wasted_mb", megabytes(m.wasted_bytes));

    let gigabytes = |bytes: u64| {
        let tenths = bytes / 100_000_000;
        format!("{}.{}", tenths / 10, tenths % 10)
    };
    put("fetched_gb", gigabytes(total));
    put("origin_gb", gigabytes(m.bytes[ORIGIN]));
    put("mobile_data_gb", gigabytes(m.cell_bytes));
    put("origin_mb", megabytes(m.bytes[ORIGIN]));
    put("fallback_mb", megabytes(m.bytes[FALLBACK]));
    let peak = m
        .origin_hours
        .iter()
        .flat_map(|hours| hours.iter().copied())
        .max()
        .unwrap_or(0);
    put("origin_peak_hour_mbit", mbit(peak));
    // Origin servers. With one artist each these say what the figures
    // per artist say; with shared origins they are the servers' load.
    let artists = m.artist_plays.len();
    let server_of = |artist: usize| crate::engine::shared_origin(scenario, artists, artist);
    let servers = (0..artists).map(server_of).max().map_or(0, |last| last + 1);
    let hours = m.origin_hours.first().map_or(0, Vec::len);
    let mut server_hours = vec![vec![0u64; hours]; servers];
    let mut server_bytes = vec![0u64; servers];
    for artist in 0..artists {
        let server = server_of(artist);
        server_bytes[server] += m.artist_bytes[artist][ORIGIN];
        for (hour, bytes) in m.origin_hours[artist].iter().enumerate() {
            server_hours[server][hour] += bytes;
        }
    }
    let mut peaks: Vec<u64> = server_hours
        .iter()
        .map(|hours| hours.iter().copied().max().unwrap_or(0))
        .collect();
    peaks.sort_unstable();
    server_bytes.sort_unstable();
    let middle = |sorted: &[u64]| sorted.get(sorted.len() / 2).copied().unwrap_or(0);
    let largest = |sorted: &[u64]| sorted.last().copied().unwrap_or(0);
    // An hour at more than half the uplink: listeners start to wait.
    let half = scenario.origin_up_kbit * 1000 / 8 * 3600 / 2;
    let busy_hours: usize = server_hours
        .iter()
        .map(|hours| hours.iter().filter(|bytes| **bytes > half).count())
        .sum();
    put("origin_servers", servers.to_string());
    put("server_peak_hour_mbit_median", mbit(middle(&peaks)));
    put("server_peak_hour_mbit_max", mbit(largest(&peaks)));
    put("server_gb_median", gigabytes(middle(&server_bytes)));
    put("server_gb_max", gigabytes(largest(&server_bytes)));
    put("server_hours_over_half_uplink", busy_hours.to_string());
    // Availability per artist: the share of an artist's plays that
    // failed, over artists that were played at all.
    let mut failed: Vec<(u64, u64)> = (0..artists)
        .filter(|artist| m.artist_plays[*artist] > 0)
        .map(|artist| (m.artist_failed[artist], m.artist_plays[artist]))
        .collect();
    failed.sort_by(|a, b| (a.0 * b.1).cmp(&(b.0 * a.1)));
    let worst = failed.last().copied().unwrap_or((0, 0));
    let tenth = failed.get(failed.len() * 9 / 10).copied().unwrap_or((0, 0));
    put(
        "artists_with_failed_plays",
        failed.iter().filter(|(f, _)| *f > 0).count().to_string(),
    );
    put("artist_failed_percent_p90", share(tenth.0, tenth.1));
    put("artist_failed_percent_worst", share(worst.0, worst.1));
    // Artists by actual plays: the top and the bottom tenth.
    let mut ranked: Vec<usize> = (0..m.artist_plays.len()).collect();
    ranked.sort_by_key(|&artist| (std::cmp::Reverse(m.artist_plays[artist]), artist));
    let tenth = ranked.len().div_ceil(10);
    let groups: [(&[usize], [&'static str; 5]); 2] = [
        (
            &ranked[..tenth],
            [
                "top_tenth_share_of_plays_percent",
                "top_tenth_origin_mb_per_artist",
                "top_tenth_fallback_mb_per_artist",
                "top_tenth_origin_and_fallback_share_percent",
                "top_tenth_origin_peak_hour_mbit",
            ],
        ),
        (
            &ranked[ranked.len() - tenth..],
            [
                "bottom_tenth_share_of_plays_percent",
                "bottom_tenth_origin_mb_per_artist",
                "bottom_tenth_fallback_mb_per_artist",
                "bottom_tenth_origin_and_fallback_share_percent",
                "bottom_tenth_origin_peak_hour_mbit",
            ],
        ),
    ];
    for (group, names) in groups {
        let sum = |f: &dyn Fn(usize) -> u64| group.iter().map(|&artist| f(artist)).sum::<u64>();
        let origin = sum(&|artist| m.artist_bytes[artist][ORIGIN]);
        let fallback = sum(&|artist| m.artist_bytes[artist][FALLBACK]);
        let everything = sum(&|artist| m.artist_bytes[artist].iter().sum());
        let peak = group
            .iter()
            .flat_map(|&artist| m.origin_hours[artist].iter().copied())
            .max()
            .unwrap_or(0);
        put(
            names[0],
            share(sum(&|artist| m.artist_plays[artist]), m.plays),
        );
        put(names[1], megabytes(origin / group.len() as u64));
        put(names[2], megabytes(fallback / group.len() as u64));
        put(names[3], share(origin + fallback, everything));
        put(names[4], mbit(peak));
    }
    // Artists in tenths by plays, most played first: how much of each
    // tenth's audio came from peers rather than an origin.
    const DECILES: [&str; 10] = [
        "peer_served_percent_artists_decile_1",
        "peer_served_percent_artists_decile_2",
        "peer_served_percent_artists_decile_3",
        "peer_served_percent_artists_decile_4",
        "peer_served_percent_artists_decile_5",
        "peer_served_percent_artists_decile_6",
        "peer_served_percent_artists_decile_7",
        "peer_served_percent_artists_decile_8",
        "peer_served_percent_artists_decile_9",
        "peer_served_percent_artists_decile_10",
    ];
    for (decile, name) in DECILES.into_iter().enumerate() {
        let group = &ranked[ranked.len() * decile / 10..ranked.len() * (decile + 1) / 10];
        let peers: u64 = group
            .iter()
            .map(|&artist| m.artist_bytes[artist][PEER])
            .sum();
        let all: u64 = group
            .iter()
            .map(|&artist| m.artist_bytes[artist].iter().sum::<u64>())
            .sum();
        put(name, share(peers, all));
    }
    // The same tenths: of the plays a listener waited on the network
    // for, how many found no online listener device holding the track.
    const UNCOVERED: [&str; 10] = [
        "no_online_holder_percent_artists_decile_1",
        "no_online_holder_percent_artists_decile_2",
        "no_online_holder_percent_artists_decile_3",
        "no_online_holder_percent_artists_decile_4",
        "no_online_holder_percent_artists_decile_5",
        "no_online_holder_percent_artists_decile_6",
        "no_online_holder_percent_artists_decile_7",
        "no_online_holder_percent_artists_decile_8",
        "no_online_holder_percent_artists_decile_9",
        "no_online_holder_percent_artists_decile_10",
    ];
    for (decile, name) in UNCOVERED.into_iter().enumerate() {
        let group = &ranked[ranked.len() * decile / 10..ranked.len() * (decile + 1) / 10];
        let asked: u64 = group
            .iter()
            .map(|&artist| m.artist_requests[artist][0])
            .sum();
        let covered: u64 = group
            .iter()
            .map(|&artist| m.artist_requests[artist][1])
            .sum();
        put(name, share(asked - covered, asked));
    }
    let asked: u64 = m.artist_requests.iter().map(|r| r[0]).sum();
    let covered: u64 = m.artist_requests.iter().map(|r| r[1]).sum();
    put("no_online_holder_percent", share(asked - covered, asked));

    // The workload, as a check that it is realistic, and what origins pay.
    put(
        "gini_artist_plays",
        permille(gini_permille(&m.artist_plays)),
    );
    let cost: Vec<u64> = (0..m.artist_plays.len())
        .filter(|&artist| m.artist_plays[artist] > 0)
        .map(|artist| m.artist_bytes[artist][ORIGIN] / m.artist_plays[artist])
        .collect();
    put("gini_origin_bytes_per_play", permille(gini_permille(&cost)));

    // Availability: the releases played since the warm-up, sampled every
    // hour. Measured: some online listener device held it. Predicted: the
    // same from the holders' uptimes, if they came and went independently.
    let active: Vec<usize> = (0..m.release_plays.len())
        .filter(|&release| m.release_plays[release] > 0 && m.listed_hours[release] > 0)
        .collect();
    put("active_releases", active.len().to_string());
    const AVAILABILITY: [[&str; 4]; 2] = [
        [
            "availability_64k_percent",
            "availability_64k_if_independent_percent",
            "active_catalogue_99_percent_available_64k_percent",
            "active_catalogue_99_percent_available_64k_if_independent_percent",
        ],
        [
            "availability_percent",
            "availability_if_independent_percent",
            "active_catalogue_99_percent_available_percent",
            "active_catalogue_99_percent_available_if_independent_percent",
        ],
    ];
    for bitrate in [1, 0] {
        let (mut seen, mut predicted, mut listed) = (0u64, 0u64, 0u64);
        let (mut seen_99, mut predicted_99) = (0u64, 0u64);
        for &release in &active {
            let hours = u64::from(m.listed_hours[release]);
            let up = u64::from(m.available_hours[release][bitrate]);
            let expected = m.predicted_ppm[release][bitrate];
            seen += up;
            predicted += expected;
            listed += hours;
            seen_99 += u64::from(up * 100 >= hours * 99);
            predicted_99 += u64::from(expected * 100 >= hours * 99_000_000);
        }
        let names = AVAILABILITY[bitrate];
        put(names[0], share(seen, listed));
        put(names[1], share(predicted, listed * 1_000_000));
        put(names[2], share(seen_99, active.len() as u64));
        put(names[3], share(predicted_99, active.len() as u64));
    }
    // How replicas follow popularity: the slope of ln(1 + replicas)
    // against ln(plays) over the releases played. 1 is in proportion;
    // 0.5 is the square root, which minimises the expected search.
    let points: Vec<(f64, f64)> = active
        .iter()
        .map(|&release| {
            (
                ln(u64::from(m.release_plays[release])),
                ln(1 + u64::from(m.release_replicas[release])),
            )
        })
        .collect();
    let n = points.len().max(1) as f64;
    let mean_x = points.iter().map(|p| p.0).sum::<f64>() / n;
    let mean_y = points.iter().map(|p| p.1).sum::<f64>() / n;
    let spread: f64 = points.iter().map(|p| (p.0 - mean_x) * (p.0 - mean_x)).sum();
    let together: f64 = points.iter().map(|p| (p.0 - mean_x) * (p.1 - mean_y)).sum();
    let slope = if spread > 0.0 { together / spread } else { 0.0 };
    let hundredths = (slope * 100.0 + if slope < 0.0 { -0.5 } else { 0.5 }) as i64;
    put(
        "replication_exponent",
        format!(
            "{}{}.{:02}",
            if hundredths < 0 { "-" } else { "" },
            hundredths.abs() / 100,
            hundredths.abs() % 100
        ),
    );

    // The busiest hour of the day: what was fetched, and what the
    // listener devices online then could have uploaded.
    let measured = (days - warmup).max(1) as u64;
    let peak = (0..24)
        .max_by_key(|&hour| {
            (
                m.hour_bytes[hour].iter().sum::<u64>(),
                std::cmp::Reverse(hour),
            )
        })
        .unwrap_or(0);
    let peak_bytes: u64 = m.hour_bytes[peak].iter().sum();
    let demand_kbit = peak_bytes * 8 / 1000 / (3600 * measured);
    let capacity_kbit = m.hour_capacity_kbit[peak] / m.hour_samples[peak].max(1);
    let one_decimal = |tenths: u64| format!("{}.{}", tenths / 10, tenths % 10);
    put("peak_hour_of_day", peak.to_string());
    put("peak_hour_demand_mbit", one_decimal(demand_kbit / 100));
    put(
        "peak_hour_peer_upload_capacity_mbit",
        one_decimal(capacity_kbit / 100),
    );
    put(
        "peak_hour_capacity_over_demand",
        one_decimal((capacity_kbit * 10).checked_div(demand_kbit).unwrap_or(0)),
    );
    put(
        "peak_hour_peer_served_percent",
        share(m.hour_bytes[peak][PEER], peak_bytes),
    );

    // Noisy sketches: how far the estimated overlap is from the real one.
    let root_mean_square = (m.sketch_error_squares.checked_div(m.sketch_pairs))
        .map_or(0, supersonic_core::fixed::isqrt);
    put(
        "sketch_overlap_error_rms",
        permille(root_mean_square.min(999)),
    );
    put(
        "sketch_true_overlap_mean",
        permille(m.sketch_true_sum.checked_div(m.sketch_pairs).unwrap_or(0)),
    );

    // Phones on mobile data: how often the radio wakes and what that
    // costs, with the scenario's energy figures.
    put(
        "mobile_data_plays_needing_network",
        m.cell_network_plays.to_string(),
    );
    put(
        "mobile_data_radio_wakeups_per_play",
        one_decimal(
            (m.cell_wakeups * 10)
                .checked_div(m.cell_network_plays)
                .unwrap_or(0),
        ),
    );
    put("mobile_data_mb", megabytes(m.cell_bytes));
    let millijoules = m.cell_wakeups * scenario.radio_wake_millijoules
        + m.cell_bytes / 1024 * scenario.radio_microjoules_per_kib / 1000;
    put(
        "mobile_data_radio_joules_per_play",
        one_decimal(
            (millijoules / 100)
                .checked_div(m.cell_network_plays)
                .unwrap_or(0),
        ),
    );
    put(
        "second_requests_sent_by_hedging",
        m.hedges_fired.to_string(),
    );
    put("holder_lookups", m.lookups.to_string());
    put("lookups_answered_by_a_mirror", m.mirror_lookups.to_string());
    put(
        "lookups_unanswered_remembered_holders_tried",
        m.remembered_lookups.to_string(),
    );
    put(
        "lookups_unanswered_nothing_to_try",
        m.unanswered_lookups.to_string(),
    );
    put(
        "origin_mb_for_starts_during_lookups",
        megabytes(m.hybrid_head_bytes),
    );
    put(
        "hours_a_revoked_release_can_still_be_served",
        scenario.grace_hours.to_string(),
    );
    let origin_days = (m.artist_plays.len() * (days - warmup).max(1)) as u64;
    put(
        "status_requests_per_origin_per_day",
        (m.status_requests[0] / origin_days.max(1)).to_string(),
    );
    put(
        "status_requests_to_fallback",
        m.status_requests[1].to_string(),
    );

    put("evictions", m.evictions.to_string());
    put("refused_requests", m.refusals.to_string());
    put(
        "attempts_on_sources_that_had_gone",
        m.dead_attempts.to_string(),
    );
    put(
        "transfers_cut_by_source_leaving",
        m.source_losses.to_string(),
    );

    // Privacy: what peers learn about each other.
    let listeners = m.uploaded.len() as u64;
    put(
        "times_neighbours_were_asked_for_a_track",
        m.asks.to_string(),
    );
    put(
        "neighbours_told_each_time",
        (m.ask_disclosures * 10)
            .checked_div(m.asks)
            .map_or("0".into(), |tenths| {
                format!("{}.{}", tenths / 10, tenths % 10)
            }),
    );
    put(
        "peers_that_saw_a_listeners_whole_library",
        (m.sketch_disclosures / listeners.max(1)).to_string(),
    );
    put("cohorts", m.cohort_sizes.len().to_string());
    put(
        "smallest_cohort",
        m.cohort_sizes
            .iter()
            .min()
            .map_or("n/a".into(), |size| size.to_string()),
    );

    // Takedowns: how long until holders that were online knew, and until
    // every holder knew.
    let horizon = days as u64 * 24 * HOUR;
    let (mut online, mut everyone, mut never) = (Vec::new(), Vec::new(), 0u64);
    for takedown in &m.takedowns {
        for &(peer, was_online) in &takedown.holders {
            let delay = match takedown.learned.get(&peer) {
                Some(&at) => at - takedown.at,
                None => {
                    never += 1;
                    horizon - takedown.at
                }
            };
            let minutes = (delay / MINUTE).min(u64::from(u32::MAX)) as u32;
            everyone.push(minutes);
            if was_online {
                online.push(minutes);
            }
        }
    }
    online.sort_unstable();
    everyone.sort_unstable();
    put("takedowns", m.takedowns.len().to_string());
    put(
        "takedown_copies_on_listener_devices",
        everyone.len().to_string(),
    );
    put(
        "takedown_online_holders_minutes_p50",
        percentile(&online, 50).to_string(),
    );
    put(
        "takedown_online_holders_minutes_p90",
        percentile(&online, 90).to_string(),
    );
    put(
        "takedown_online_holders_minutes_max",
        percentile(&online, 100).to_string(),
    );
    put(
        "takedown_all_holders_hours_p90",
        (percentile(&everyone, 90) / 60).to_string(),
    );
    put("takedown_holders_never_told", never.to_string());
    put(
        "unallocated_subscription_cents",
        m.unallocated_cents.to_string(),
    );
    let _ = scenario;
    out
}

/// One row per day.
pub fn daily_csv(m: &Metrics) -> String {
    let mut out = String::from(
        "day,plays,already_on_device,failed,peer_bytes,origin_bytes,fallback_bytes,peer_served_percent,ttfa_ms_p50,ttfa_ms_p95,ttfa_ms_p99\n",
    );
    for (day, d) in m.days.iter().enumerate() {
        let mut ttfa = d.ttfa.clone();
        ttfa.sort_unstable();
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{},{}\n",
            day + 1,
            d.plays,
            d.local,
            d.failed,
            d.bytes[PEER],
            d.bytes[ORIGIN],
            d.bytes[FALLBACK],
            share(d.bytes[PEER], d.bytes.iter().sum()),
            percentile(&ttfa, 50),
            percentile(&ttfa, 95),
            percentile(&ttfa, 99),
        ));
    }
    out
}

/// One row per artist, most played first.
pub fn artists_csv(m: &Metrics) -> String {
    let mut ranked: Vec<usize> = (0..m.artist_plays.len()).collect();
    ranked.sort_by_key(|&artist| (std::cmp::Reverse(m.artist_plays[artist]), artist));
    let mut out = String::from(
        "rank_by_plays,artist,plays,earned_cents,earned_cents_if_pooled,peer_bytes,origin_bytes,fallback_bytes,origin_and_fallback_share_percent,origin_peak_hour_mbit\n",
    );
    for (rank, &artist) in ranked.iter().enumerate() {
        let bytes = m.artist_bytes[artist];
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{}\n",
            rank + 1,
            artist + 1,
            m.artist_plays[artist],
            m.earned_user_centric[artist],
            m.earned_pro_rata[artist],
            bytes[PEER],
            bytes[ORIGIN],
            bytes[FALLBACK],
            share(bytes[ORIGIN] + bytes[FALLBACK], bytes.iter().sum()),
            mbit(m.origin_hours[artist].iter().copied().max().unwrap_or(0)),
        ));
    }
    out
}

/// The headline numbers as `name,value` lines.
pub fn summary_csv(summary: &Summary) -> String {
    let mut out = String::from("metric,value\n");
    for (name, value) in summary {
        out.push_str(&format!("{name},{value}\n"));
    }
    out
}

/// Several runs side by side: one row per metric, one column per run.
pub fn comparison_csv(runs: &[(String, Summary)]) -> String {
    let mut out = String::from("metric");
    for (name, _) in runs {
        out.push_str(&format!(",{name}"));
    }
    out.push('\n');
    if let Some((_, first)) = runs.first() {
        for (row, (metric, _)) in first.iter().enumerate() {
            out.push_str(metric);
            for (_, summary) in runs {
                out.push_str(&format!(",{}", summary[row].1));
            }
            out.push('\n');
        }
    }
    out
}

fn value<'a>(summary: &'a Summary, name: &str) -> &'a str {
    summary
        .iter()
        .find(|(metric, _)| *metric == name)
        .map_or("?", |(_, v)| v.as_str())
}

/// A Markdown table of chosen metrics, one row per run.
pub fn table(runs: &[(String, Summary)], columns: &[(&str, &str)]) -> String {
    let mut out = String::from("| Run |");
    for (heading, _) in columns {
        out.push_str(&format!(" {heading} |"));
    }
    out.push_str("\n|---|");
    out.push_str(&"---:|".repeat(columns.len()));
    out.push('\n');
    for (name, summary) in runs {
        out.push_str(&format!("| {name} |"));
        for (_, metric) in columns {
            out.push_str(&format!(" {} |", value(summary, metric)));
        }
        out.push('\n');
    }
    out
}

/// The short report of one run.
pub fn report(scenario: &Scenario, summary: &Summary) -> String {
    let v = |name: &str| value(summary, name).to_string();
    let mut out = format!(
        "# Simulation report\n\n{} listeners, {} artists, {} days of which the first {} are warm-up, seed {}.\n\n\
         These numbers come from a model. What the model assumes is in\n\
         `docs/decisions/0016-simulator-model.md`; the scenario is in `scenario.txt`\n\
         next to this file, and running it again gives the same numbers.\n\n",
        scenario.listeners, scenario.artists, scenario.days,
        scenario.warmup_days,
        scenario.seed
    );
    out.push_str(&format!(
        "## Headlines\n\n\
         - **Traffic served by peers:** {}% of fetched audio bytes ({}% in the last 30 days). Artist origins {}%, fallback origin {}%.\n\
         - **Plays:** {}, of which {}% were already on the device and {} ({}%) found no source.\n\
         - **Time to first audio** (plays that needed the network): p50 {} ms, p95 {} ms, p99 {} ms.\n\
         - **Gini of artist earnings:** {} (it would be {} if subscriptions were pooled).\n\
         - **Gini of serving load across listener devices:** {}. Phones uploaded {}%, laptops {}%, supporters {}%.\n\
         - **Hash failures:** {}.\n\
         - **Origin bandwidth:** {} MB in total; busiest hour of any origin {} Mbit/s. Fallback origin {} MB.\n\
         - **Bottom tenth of artists:** {} MB per origin, {}% of their audio came from an origin or the fallback.\n\
         - **Top tenth of artists:** {} MB per origin, {}% of their audio came from an origin or the fallback.\n\n",
        v("peer_served_percent"),
        v("peer_served_percent_last_30_days"),
        v("origin_served_percent"),
        v("fallback_served_percent"),
        v("plays"),
        v("plays_already_on_device_percent"),
        v("plays_failed"),
        v("plays_failed_percent"),
        v("ttfa_ms_p50"),
        v("ttfa_ms_p95"),
        v("ttfa_ms_p99"),
        v("gini_artist_earnings"),
        v("gini_artist_earnings_if_pooled"),
        v("gini_serving_load"),
        v("upload_by_phones_percent"),
        v("upload_by_laptops_percent"),
        v("upload_by_supporters_percent"),
        v("hash_failures"),
        v("origin_mb"),
        v("origin_peak_hour_mbit"),
        v("fallback_mb"),
        v("bottom_tenth_origin_mb_per_artist"),
        v("bottom_tenth_origin_and_fallback_share_percent"),
        v("top_tenth_origin_mb_per_artist"),
        v("top_tenth_origin_and_fallback_share_percent"),
    ));
    out.push_str("## All numbers\n\n| Metric | Value |\n|---|---:|\n");
    for (name, value) in summary {
        out.push_str(&format!("| {name} | {value} |\n"));
    }
    out.push_str("\nPer day: `daily.csv`. Per artist: `artists.csv`.\n");
    out
}

/// The headline numbers of the runs that were repeated with five seeds:
/// the mean and the 95% confidence interval of the mean, and of each
/// run's difference from the baseline with the same seed.
fn spread(runs: &[(String, Summary)]) -> String {
    const METRICS: [(&str, &str); 7] = [
        ("Peers %", "peer_served_percent"),
        ("Origins GB", "origin_gb"),
        ("On device %", "plays_already_on_device_percent"),
        ("First audio p50 ms", "ttfa_ms_p50"),
        ("p95 ms", "ttfa_ms_p95"),
        ("No online holder %", "no_online_holder_percent"),
        (
            "Least played tenth: peers %",
            "peer_served_percent_artists_decile_10",
        ),
    ];
    // (heading, the run with seed 1, the prefix of its other seeds)
    const GROUPS: [(&str, &str, &str); 4] = [
        ("baseline", "baseline", "seed-"),
        (
            "lookup-tracker-hybrid",
            "lookup-tracker-hybrid",
            "lookup-tracker-hybrid-seed-",
        ),
        (
            "lookup-origin-hybrid",
            "lookup-origin-hybrid",
            "lookup-origin-hybrid-seed-",
        ),
        ("all", "all", "all-seed-"),
    ];
    let number = |name: &str, metric: &str| -> Option<f64> {
        let (_, summary) = runs.iter().find(|(run, _)| run == name)?;
        value(summary, metric).parse().ok()
    };
    let series = |first: &str, prefix: &str, metric: &str| -> Vec<f64> {
        std::iter::once(first.to_string())
            .chain((2..=5).map(|seed| format!("{prefix}{seed}")))
            .filter_map(|name| number(&name, metric))
            .collect()
    };
    // Student's t for a 95% interval, by degrees of freedom.
    const T: [f64; 5] = [0.0, 12.706, 4.303, 3.182, 2.776];
    let interval = |values: &[f64]| -> String {
        let n = values.len();
        if !(2..=5).contains(&n) {
            return "n/a".into();
        }
        let mean = values.iter().sum::<f64>() / n as f64;
        let variance = values.iter().map(|v| (v - mean) * (v - mean)).sum::<f64>() / (n - 1) as f64;
        let half = T[n - 1] * (variance / n as f64).sqrt();
        format!("{mean:.1} ± {half:.1}")
    };
    let mut out = String::from(
        "## Headline numbers with their spread\n\n\
         Mean and 95% confidence interval of the mean over five seeds (five different \
         worlds: other listeners, artists and devices). The rows marked \"vs baseline\" \
         are differences from the baseline with the same seed.\n\n| Run |",
    );
    for (heading, _) in METRICS {
        out.push_str(&format!(" {heading} |"));
    }
    out.push_str("\n|---|");
    out.push_str(&"---:|".repeat(METRICS.len()));
    out.push('\n');
    for (heading, first, prefix) in GROUPS {
        out.push_str(&format!("| {heading} |"));
        for (_, metric) in METRICS {
            out.push_str(&format!(" {} |", interval(&series(first, prefix, metric))));
        }
        out.push('\n');
        if heading != "baseline" {
            out.push_str(&format!("| {heading} vs baseline |"));
            for (_, metric) in METRICS {
                let own = series(first, prefix, metric);
                let base = series("baseline", "seed-", metric);
                let differences: Vec<f64> = if own.len() == base.len() {
                    own.iter().zip(&base).map(|(a, b)| a - b).collect()
                } else {
                    Vec::new()
                };
                out.push_str(&format!(" {} |", interval(&differences)));
            }
            out.push('\n');
        }
    }
    out.push('\n');
    out
}

/// The report of the comparison suite.
pub fn suite_report(scenario: &Scenario, runs: &[(String, Summary)]) -> String {
    let pick = |names: &[&str]| -> Vec<(String, Summary)> {
        runs.iter()
            .filter(|(name, _)| names.contains(&name.as_str()))
            .cloned()
            .collect()
    };
    let mut out = format!(
        "# Simulation suite\n\n{} listeners, {} artists, {} days, seed {}.\n\n\
         `baseline` is the protocol as the node implements it today. Every other\n\
         run changes only what its name says. The listeners, their devices and\n\
         what they play are identical in every run with the same seed, catalogue\n\
         and share of supporters. The first {} days are warm-up and not measured. All numbers: `comparison.csv`; each run has its own\n\
         directory with a report, the scenario and per-day and per-artist CSVs.\n\n\
         These numbers come from a model: see\n\
         `docs/decisions/0016-simulator-model.md` for what it assumes.\n\n",
        scenario.listeners, scenario.artists, scenario.days,
        scenario.seed,
        scenario.warmup_days
    );
    let mut section = |title: &str, note: &str, names: &[&str], columns: &[(&str, &str)]| {
        out.push_str(&format!("## {title}\n\n"));
        if !note.is_empty() {
            out.push_str(&format!("{note}\n\n"));
        }
        let chosen = if names.is_empty() {
            runs.to_vec()
        } else {
            pick(names)
        };
        out.push_str(&table(&chosen, columns));
        out.push('\n');
    };
    section(
        "Every run",
        "",
        &[],
        &[
            ("Peers %", "peer_served_percent"),
            ("Origins %", "origin_served_percent"),
            ("Fallback %", "fallback_served_percent"),
            ("Fetched GB", "fetched_gb"),
            ("On device %", "plays_already_on_device_percent"),
            ("Failed plays", "plays_failed"),
            ("First audio p50 ms", "ttfa_ms_p50"),
            ("p95", "ttfa_ms_p95"),
            ("p99", "ttfa_ms_p99"),
            ("No online holder %", "no_online_holder_percent"),
        ],
    );
    section(
        "How much is chance",
        "The baseline with five seeds: different listeners, artists and devices each time.",
        &["baseline", "seed-2", "seed-3", "seed-4", "seed-5"],
        &[
            ("Peers %", "peer_served_percent"),
            ("On device %", "plays_already_on_device_percent"),
            ("First audio p50 ms", "ttfa_ms_p50"),
            ("p95", "ttfa_ms_p95"),
            ("No online holder %", "no_online_holder_percent"),
            ("Gini artist plays", "gini_artist_plays"),
            ("Gini origin bytes per play", "gini_origin_bytes_per_play"),
        ],
    );
    drop(section);
    out.push_str(&spread(runs));
    let mut section = |title: &str, note: &str, names: &[&str], columns: &[(&str, &str)]| {
        out.push_str(&format!("## {title}\n\n"));
        if !note.is_empty() {
            out.push_str(&format!("{note}\n\n"));
        }
        out.push_str(&table(&pick(names), columns));
        out.push('\n');
    };
    section(
        "Finding a peer that has the track",
        "\"No online holder\" is the share of plays waiting on the network for which no \
         online listener device held the whole track at the bitrate wanted. The rest \
         could have come from a peer, had the listener's device known whom to ask.",
        &[
            "baseline",
            "sketch",
            "sketch-eps-3",
            "sketch-eps-2",
            "sketch-eps-1",
            "cohort",
            "lookup-tracker",
            "all",
            "all-sketch",
            "all-lookup-tracker-hybrid",
        ],
        &[
            ("Peers %", "peer_served_percent"),
            (
                "First audio from a peer %",
                "first_audio_from_a_peer_percent",
            ),
            ("No online holder %", "no_online_holder_percent"),
            ("p95 ms", "ttfa_ms_p95"),
            (
                "Asks of neighbours",
                "times_neighbours_were_asked_for_a_track",
            ),
            ("Neighbours told each time", "neighbours_told_each_time"),
            (
                "Peers that saw a listener's whole library",
                "peers_that_saw_a_listeners_whole_library",
            ),
            ("Sketch: true overlap, mean", "sketch_true_overlap_mean"),
            ("Sketch: error of estimate, rms", "sketch_overlap_error_rms"),
            ("Cohorts", "cohorts"),
            ("Smallest", "smallest_cohort"),
            ("Lookups", "holder_lookups"),
        ],
    );
    section(
        "Looking further for a holder",
        "When no neighbour has the track. Tracker: one party knows which online device \
         holds which track. Origin: the artist's origin knows it for its own releases. \
         DHT: holders leave records anyone can read; slower, and records linger after a \
         device has gone. Cohort: 30 more devices of the listener's cohort are asked. \
         Hybrid: the origin sends the first chunks while the lookup runs.",
        &[
            "baseline",
            "lookup-tracker",
            "lookup-origin",
            "lookup-dht",
            "lookup-cohort",
            "lookup-tracker-hybrid",
            "lookup-origin-hybrid",
            "lookup-dht-hybrid",
            "all",
            "all-lookup-tracker-hybrid",
            "all-lookup-origin-hybrid",
        ],
        &[
            ("Peers %", "peer_served_percent"),
            ("Origins GB", "origin_gb"),
            ("of which starts, MB", "origin_mb_for_starts_during_lookups"),
            ("p50 ms", "ttfa_ms_p50"),
            ("p95", "ttfa_ms_p95"),
            ("p99", "ttfa_ms_p99"),
            ("Lookups", "holder_lookups"),
            (
                "Attempts on devices that had gone",
                "attempts_on_sources_that_had_gone",
            ),
            (
                "Devices told what is wanted, per ask",
                "neighbours_told_each_time",
            ),
            (
                "Least played tenth: peers %",
                "peer_served_percent_artists_decile_10",
            ),
            ("Upload by supporters %", "upload_by_supporters_percent"),
        ],
    );
    section(
        "Freshness: how long a device serves on its last check, and how often it checks",
        "A device that has not heard of a revocation can go on serving for the grace \
         period after its last check: that is the worst case in the second column. \
         The takedown columns are what was measured for the takedowns in the run.",
        &[
            "no-refresh",
            "grace-24h-refresh-1h",
            "baseline",
            "grace-24h-refresh-24h",
            "grace-72h-refresh-1h",
            "grace-72h-refresh-6h",
            "grace-72h-refresh-24h",
            "grace-7d-refresh-1h",
            "grace-7d-refresh-6h",
            "grace-7d-refresh-24h",
        ],
        &[
            ("Peers %", "peer_served_percent"),
            (
                "Worst case: hours a revoked release is still served",
                "hours_a_revoked_release_can_still_be_served",
            ),
            ("Refused requests", "refused_requests"),
            (
                "Status requests per origin per day",
                "status_requests_per_origin_per_day",
            ),
            (
                "Online holders told: p50 min",
                "takedown_online_holders_minutes_p50",
            ),
            ("p90 min", "takedown_online_holders_minutes_p90"),
            ("All holders told: p90 h", "takedown_all_holders_hours_p90"),
        ],
    );
    section(
        "What a full cache evicts",
        "Availability: of the releases played, sampled hourly, the share of time some \
         online listener device held one. Replication exponent: how replicas follow \
         plays (1 = in proportion, 0.5 = square root, the reference).",
        &[
            "baseline",
            "rarity-local",
            "rarity-hint",
            "keep-score-7",
            "keep-score-14",
            "keep-score-30",
            "keep-score-14-local",
            "marginal-7",
            "marginal-14",
            "marginal-30",
            "marginal-14-local",
            "keep-heads",
        ],
        &[
            ("Peers %", "peer_served_percent"),
            ("On device %", "plays_already_on_device_percent"),
            ("Origins GB", "origin_gb"),
            ("Availability %", "availability_percent"),
            (
                "Catalogue 99% available %",
                "active_catalogue_99_percent_available_percent",
            ),
            ("Replication exponent", "replication_exponent"),
            (
                "Least played tenth: peers %",
                "peer_served_percent_artists_decile_10",
            ),
            ("Evictions", "evictions"),
        ],
    );
    section(
        "Starting playback",
        "Time to first audio for plays that needed the network, ms. Slow peers: 20% of \
         requests to a peer are 400 ms slow and no play is slow on the listener's side; \
         slow clients: the reverse.",
        &[
            "baseline",
            "hedge",
            "hedge-at-once",
            "prefetch",
            "nat-aware",
            "lookup-tracker",
            "slow-peers",
            "slow-peers-hedge",
            "slow-clients",
            "slow-clients-hedge",
            "all",
        ],
        &[
            ("p50", "ttfa_ms_p50"),
            ("p95", "ttfa_ms_p95"),
            ("p99", "ttfa_ms_p99"),
            ("All plays p95", "ttfa_all_plays_ms_p95"),
            (
                "Start fetched ahead %",
                "plays_with_start_fetched_ahead_percent",
            ),
            ("Second requests", "second_requests_sent_by_hedging"),
            ("Wasted MB", "wasted_mb"),
            (
                "Relayed % of peer traffic",
                "relayed_share_of_peer_traffic_percent",
            ),
        ],
    );
    section(
        "How much is fetched",
        "",
        &[
            "baseline",
            "skip-gated",
            "burst-after-30s",
            "high-160k",
            "all",
        ],
        &[
            ("Fetched GB", "fetched_gb"),
            ("Origins GB", "origin_gb"),
            ("Peers %", "peer_served_percent"),
            ("Mobile data GB", "mobile_data_gb"),
            (
                "Radio wake-ups per play",
                "mobile_data_radio_wakeups_per_play",
            ),
            ("Radio J per play", "mobile_data_radio_joules_per_play"),
            ("Bytes at 64k %", "share_of_bytes_at_64k_percent"),
            ("Peers % at 64k", "peer_served_percent_at_64k"),
            ("Peers % at high rate", "peer_served_percent_at_128k"),
        ],
    );
    let popularity = [
        "baseline",
        "lookup-tracker",
        "all",
        "all-lookup-tracker-hybrid",
        "zipf-0.8",
        "zipf-1.2",
        "50-artists",
        "50-artists-all",
    ];
    section(
        "Peer-served % by artist popularity",
        "Tenths of artists, most played first.",
        &popularity,
        &[
            ("1", "peer_served_percent_artists_decile_1"),
            ("2", "peer_served_percent_artists_decile_2"),
            ("3", "peer_served_percent_artists_decile_3"),
            ("4", "peer_served_percent_artists_decile_4"),
            ("5", "peer_served_percent_artists_decile_5"),
            ("6", "peer_served_percent_artists_decile_6"),
            ("7", "peer_served_percent_artists_decile_7"),
            ("8", "peer_served_percent_artists_decile_8"),
            ("9", "peer_served_percent_artists_decile_9"),
            ("10", "peer_served_percent_artists_decile_10"),
            (
                "Top tenth's share of plays %",
                "top_tenth_share_of_plays_percent",
            ),
        ],
    );
    section(
        "No online holder %, by artist popularity",
        "",
        &popularity,
        &[
            ("1", "no_online_holder_percent_artists_decile_1"),
            ("2", "no_online_holder_percent_artists_decile_2"),
            ("3", "no_online_holder_percent_artists_decile_3"),
            ("4", "no_online_holder_percent_artists_decile_4"),
            ("5", "no_online_holder_percent_artists_decile_5"),
            ("6", "no_online_holder_percent_artists_decile_6"),
            ("7", "no_online_holder_percent_artists_decile_7"),
            ("8", "no_online_holder_percent_artists_decile_8"),
            ("9", "no_online_holder_percent_artists_decile_9"),
            ("10", "no_online_holder_percent_artists_decile_10"),
        ],
    );
    section(
        "How many supporters",
        "Share of listeners running a desktop supporter node: 0, 2, 5, 8 (the baseline \
         and `all`) and 15%.",
        &[
            "supporters-0",
            "supporters-2",
            "supporters-5",
            "baseline",
            "supporters-15",
            "all-supporters-0",
            "all-supporters-2",
            "all",
            "all-supporters-15",
        ],
        &[
            ("Peers %", "peer_served_percent"),
            ("Origins GB", "origin_gb"),
            (
                "Least played tenth: MB per origin",
                "bottom_tenth_origin_mb_per_artist",
            ),
            (
                "origin+fallback %",
                "bottom_tenth_origin_and_fallback_share_percent",
            ),
            (
                "Most played tenth: origin+fallback %",
                "top_tenth_origin_and_fallback_share_percent",
            ),
            ("No online holder %", "no_online_holder_percent"),
            ("Availability %", "availability_percent"),
            ("Upload by supporters %", "upload_by_supporters_percent"),
        ],
    );
    section(
        "Availability and capacity",
        "Availability as measured, and as the holders' uptimes would predict if devices \
         came and went independently. Capacity: what the listener devices online at the \
         busiest hour could upload, against what was fetched then.",
        &[
            "baseline",
            "supporters-0",
            "supporters-15",
            "lookup-tracker",
            "all",
        ],
        &[
            ("Releases played", "active_releases"),
            ("Availability %", "availability_percent"),
            ("if independent", "availability_if_independent_percent"),
            (
                "Catalogue 99% available %",
                "active_catalogue_99_percent_available_percent",
            ),
            (
                "if independent",
                "active_catalogue_99_percent_available_if_independent_percent",
            ),
            ("At 64k: availability %", "availability_64k_percent"),
            ("if independent", "availability_64k_if_independent_percent"),
            ("Peak demand Mbit/s", "peak_hour_demand_mbit"),
            (
                "Peer capacity Mbit/s",
                "peak_hour_peer_upload_capacity_mbit",
            ),
            ("Peers % at peak", "peak_hour_peer_served_percent"),
        ],
    );
    section(
        "Who serves, who earns, who pays",
        "The Gini of plays is set by what listeners like; no protocol choice changes \
         it. It is here to check the workload.",
        &[
            "baseline",
            "lookup-tracker",
            "all",
            "supporters-0",
            "zipf-0.8",
            "zipf-1.2",
        ],
        &[
            ("Gini serving load", "gini_serving_load"),
            ("Phones %", "upload_by_phones_percent"),
            ("Laptops %", "upload_by_laptops_percent"),
            ("Supporters %", "upload_by_supporters_percent"),
            ("Gini artist plays", "gini_artist_plays"),
            ("Gini earnings", "gini_artist_earnings"),
            ("if pooled", "gini_artist_earnings_if_pooled"),
            ("Gini origin bytes per play", "gini_origin_bytes_per_play"),
            ("Busiest origin hour Mbit/s", "origin_peak_hour_mbit"),
        ],
    );
    section(
        "Devices that send bad data",
        "0.5% (baseline), 5% and 20% of listener devices corrupt half of what they send.",
        &["baseline", "hostile-5", "hostile-20"],
        &[
            ("Chunks that failed", "hash_failures"),
            ("Wasted MB", "wasted_mb"),
            ("Peers %", "peer_served_percent"),
            ("p50 ms", "ttfa_ms_p50"),
            ("p95", "ttfa_ms_p95"),
            ("p99", "ttfa_ms_p99"),
        ],
    );
    out.push_str("## Takedowns\n\n");
    out.push_str(&table(
        &pick(&["baseline", "no-refresh", "gossip", "all"]),
        &[
            ("Copies on devices", "takedown_copies_on_listener_devices"),
            (
                "Online holders told: p50 min",
                "takedown_online_holders_minutes_p50",
            ),
            ("p90 min", "takedown_online_holders_minutes_p90"),
            ("max min", "takedown_online_holders_minutes_max"),
            ("All holders told: p90 h", "takedown_all_holders_hours_p90"),
            ("Never told", "takedown_holders_never_told"),
        ],
    ));
    out
}
