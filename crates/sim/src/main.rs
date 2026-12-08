//! `supersonic-sim`: run one scenario, or the comparison suite.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use supersonic_sim::config::Scenario;
use supersonic_sim::engine::Sim;
use supersonic_sim::report::{self, Summary};

const USAGE: &str = "\
supersonic-sim: the Supersonic simulator

  supersonic-sim run   [--scenario FILE] [--set KEY=VALUE]... [--out DIR]
  supersonic-sim suite [--scenario FILE] [--set KEY=VALUE]... [--out DIR] [--jobs N]
  supersonic-sim crowd
  supersonic-sim defaults

run       one scenario: writes report.md, summary.csv, daily.csv,
          artists.csv and scenario.txt into DIR (default: sim-out).
suite     the baseline, every proposed feature on its own, everything
          together, the supporter sweep and checks on the main
          assumptions: one directory per run, plus comparison.csv and
          report.md.
crowd     a separate, coarse model of release night: a crowd of fans
          starting one new track at once. Prints a table.
defaults  prints the default scenario, with every setting.

The same scenario always gives the same numbers.
";

/// Everything proposed, together.
const ALL: &[(&str, &str)] = &[
    ("overlay", "cohort"),
    ("hedge", "2"),
    ("prefetch", "4"),
    ("eviction", "marginal_14"),
    ("keep_heads", "true"),
    ("nat_aware", "true"),
    ("fetch_window_secs", "35"),
    ("control_gossip", "true"),
    ("fallback_origin", "true"),
];

/// The catalogue of the original brief: 50 artists with larger
/// catalogues, about 1,400 tracks.
const FIFTY_ARTISTS: &[(&str, &str)] = &[
    ("artists", "50"),
    ("catalogue_min", "2"),
    ("catalogue_max", "8"),
    ("new_release_every_days", "45"),
];

const LOOKUP_COHORT: &[(&str, &str)] = &[("overlay", "cohort"), ("holder_lookup", "cohort")];
const TRACKER_HYBRID: &[(&str, &str)] = &[("holder_lookup", "tracker"), ("hybrid_start", "true")];
const ORIGIN_HYBRID: &[(&str, &str)] = &[("holder_lookup", "origin"), ("hybrid_start", "true")];
const SLOW_PEERS: &[(&str, &str)] = &[("slow_peer_percent", "20"), ("slow_client_percent", "0")];
const SLOW_PEERS_HEDGED: &[(&str, &str)] = &[
    ("slow_peer_percent", "20"),
    ("slow_client_percent", "0"),
    ("hedge", "2"),
];
const SLOW_CLIENTS: &[(&str, &str)] = &[("slow_peer_percent", "0"), ("slow_client_percent", "20")];
const SLOW_CLIENTS_HEDGED: &[(&str, &str)] = &[
    ("slow_peer_percent", "0"),
    ("slow_client_percent", "20"),
    ("hedge", "2"),
];

/// Settings changed from the scenario given.
type Changes = &'static [(&'static str, &'static str)];
/// One run of the suite: its name, what it changes, and whether everything
/// proposed is switched on as well.
type Run = (&'static str, Changes, bool);

/// The comparison suite: a name, what it changes from the scenario given,
/// and whether everything proposed is switched on as well. The baseline is
/// the protocol as the node implements it today.
const SUITE: &[Run] = &[
    ("baseline", &[], false),
    ("no-refresh", &[("refresh_hours", "0")], false),
    // One proposed feature at a time.
    ("fallback", &[("fallback_origin", "true")], false),
    ("sketch", &[("overlay", "sketch")], false),
    (
        "sketch-eps-3",
        &[("overlay", "sketch"), ("sketch_epsilon", "3")],
        false,
    ),
    (
        "sketch-eps-2",
        &[("overlay", "sketch"), ("sketch_epsilon", "2")],
        false,
    ),
    (
        "sketch-eps-1",
        &[("overlay", "sketch"), ("sketch_epsilon", "1")],
        false,
    ),
    ("cohort", &[("overlay", "cohort")], false),
    ("hedge", &[("hedge", "2")], false),
    (
        "hedge-at-once",
        &[("hedge", "2"), ("hedge_after_ms", "0")],
        false,
    ),
    ("prefetch", &[("prefetch", "4")], false),
    ("rarity-local", &[("eviction", "rarity_local")], false),
    ("rarity-hint", &[("eviction", "rarity_hint")], false),
    ("keep-score-7", &[("eviction", "keep_score_7")], false),
    ("keep-score-14", &[("eviction", "keep_score_14")], false),
    ("keep-score-30", &[("eviction", "keep_score_30")], false),
    (
        "keep-score-14-local",
        &[("eviction", "keep_score_14"), ("eviction_hints", "false")],
        false,
    ),
    ("marginal-7", &[("eviction", "marginal_7")], false),
    ("marginal-14", &[("eviction", "marginal_14")], false),
    ("marginal-30", &[("eviction", "marginal_30")], false),
    (
        "marginal-14-local",
        &[("eviction", "marginal_14"), ("eviction_hints", "false")],
        false,
    ),
    ("keep-heads", &[("keep_heads", "true")], false),
    ("nat-aware", &[("nat_aware", "true")], false),
    ("skip-gated", &[("fetch_window_secs", "35")], false),
    (
        "burst-after-30s",
        &[("fetch_window_secs", "35"), ("burst_after_secs", "30")],
        false,
    ),
    ("gossip", &[("control_gossip", "true")], false),
    // Suggested by the baseline's result: most misses are tracks that
    // some online device holds. Four ways of finding it, and each with
    // the start of the track coming from the origin meanwhile.
    ("lookup-tracker", &[("holder_lookup", "tracker")], false),
    ("lookup-origin", &[("holder_lookup", "origin")], false),
    ("lookup-dht", &[("holder_lookup", "dht")], false),
    ("lookup-cohort", LOOKUP_COHORT, false),
    ("lookup-tracker-hybrid", TRACKER_HYBRID, false),
    ("lookup-origin-hybrid", ORIGIN_HYBRID, false),
    (
        "lookup-dht-hybrid",
        &[("holder_lookup", "dht"), ("hybrid_start", "true")],
        false,
    ),
    // Everything together, with either way of finding peers.
    ("all", &[], true),
    ("all-sketch", &[("overlay", "sketch")], true),
    ("all-lookup-tracker-hybrid", TRACKER_HYBRID, true),
    ("all-lookup-origin-hybrid", ORIGIN_HYBRID, true),
    // How long a device serves without a fresh revocation check, and how
    // often it checks. The baseline is 24 h and 6 h.
    ("grace-24h-refresh-1h", &[("refresh_hours", "1")], false),
    ("grace-24h-refresh-24h", &[("refresh_hours", "24")], false),
    (
        "grace-72h-refresh-1h",
        &[("grace_hours", "72"), ("refresh_hours", "1")],
        false,
    ),
    ("grace-72h-refresh-6h", &[("grace_hours", "72")], false),
    (
        "grace-72h-refresh-24h",
        &[("grace_hours", "72"), ("refresh_hours", "24")],
        false,
    ),
    (
        "grace-7d-refresh-1h",
        &[("grace_hours", "168"), ("refresh_hours", "1")],
        false,
    ),
    ("grace-7d-refresh-6h", &[("grace_hours", "168")], false),
    (
        "grace-7d-refresh-24h",
        &[("grace_hours", "168"), ("refresh_hours", "24")],
        false,
    ),
    // How many listeners need to run a desktop supporter node?
    ("supporters-0", &[("supporter_percent", "0")], false),
    ("supporters-2", &[("supporter_percent", "2")], false),
    ("supporters-5", &[("supporter_percent", "5")], false),
    ("supporters-15", &[("supporter_percent", "15")], false),
    ("all-supporters-0", &[("supporter_percent", "0")], true),
    ("all-supporters-2", &[("supporter_percent", "2")], true),
    ("all-supporters-15", &[("supporter_percent", "15")], true),
    // Not switches but checks on the assumptions that matter most.
    ("zipf-0.8", &[("popularity_exponent_percent", "80")], false),
    ("zipf-1.2", &[("popularity_exponent_percent", "120")], false),
    ("high-160k", &[("high_bitrate_kbit", "160")], false),
    ("slow-peers", SLOW_PEERS, false),
    ("slow-peers-hedge", SLOW_PEERS_HEDGED, false),
    ("slow-clients", SLOW_CLIENTS, false),
    ("slow-clients-hedge", SLOW_CLIENTS_HEDGED, false),
    ("hostile-5", &[("faulty_permille", "50")], false),
    ("hostile-20", &[("faulty_permille", "200")], false),
    ("50-artists", FIFTY_ARTISTS, false),
    ("50-artists-all", FIFTY_ARTISTS, true),
    // The same baseline with other seeds: how much is chance.
    ("seed-2", &[("seed", "2")], false),
    ("seed-3", &[("seed", "3")], false),
    ("seed-4", &[("seed", "4")], false),
    ("seed-5", &[("seed", "5")], false),
    (
        "lookup-tracker-hybrid-seed-2",
        &[("seed", "2"), TRACKER_HYBRID[0], TRACKER_HYBRID[1]],
        false,
    ),
    (
        "lookup-tracker-hybrid-seed-3",
        &[("seed", "3"), TRACKER_HYBRID[0], TRACKER_HYBRID[1]],
        false,
    ),
    (
        "lookup-tracker-hybrid-seed-4",
        &[("seed", "4"), TRACKER_HYBRID[0], TRACKER_HYBRID[1]],
        false,
    ),
    (
        "lookup-tracker-hybrid-seed-5",
        &[("seed", "5"), TRACKER_HYBRID[0], TRACKER_HYBRID[1]],
        false,
    ),
    (
        "lookup-origin-hybrid-seed-2",
        &[("seed", "2"), ORIGIN_HYBRID[0], ORIGIN_HYBRID[1]],
        false,
    ),
    (
        "lookup-origin-hybrid-seed-3",
        &[("seed", "3"), ORIGIN_HYBRID[0], ORIGIN_HYBRID[1]],
        false,
    ),
    (
        "lookup-origin-hybrid-seed-4",
        &[("seed", "4"), ORIGIN_HYBRID[0], ORIGIN_HYBRID[1]],
        false,
    ),
    (
        "lookup-origin-hybrid-seed-5",
        &[("seed", "5"), ORIGIN_HYBRID[0], ORIGIN_HYBRID[1]],
        false,
    ),
    ("all-seed-2", &[("seed", "2")], true),
    ("all-seed-3", &[("seed", "3")], true),
    ("all-seed-4", &[("seed", "4")], true),
    ("all-seed-5", &[("seed", "5")], true),
];

struct Args {
    scenario: Scenario,
    out: PathBuf,
    jobs: usize,
}

fn parse(args: &[String]) -> Result<Args, String> {
    let mut scenario = Scenario::default();
    let mut sets = Vec::new();
    let mut out = PathBuf::from("sim-out");
    let mut jobs = std::thread::available_parallelism().map_or(1, |n| n.get());
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        let mut value = || rest.next().ok_or_else(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--scenario" => {
                let path = value()?;
                let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
                scenario = Scenario::parse(&text).map_err(|e| format!("{path}: {e}"))?;
            }
            "--set" => sets.push(value()?.clone()),
            "--out" => out = PathBuf::from(value()?),
            "--jobs" => {
                jobs = value()?
                    .parse()
                    .map_err(|_| "--jobs needs a number".to_string())?
            }
            other => return Err(format!("unknown argument `{other}`")),
        }
    }
    for set in sets {
        let (key, value) = set
            .split_once('=')
            .ok_or_else(|| format!("--set {set}: expected KEY=VALUE"))?;
        scenario.set(key.trim(), value.trim())?;
    }
    scenario.check()?;
    Ok(Args {
        scenario,
        out,
        jobs: jobs.max(1),
    })
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}

fn run_one(scenario: &Scenario, out: &Path) -> Result<Summary, String> {
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let metrics = Sim::new(scenario).run();
    let summary = report::summarize(scenario, &metrics);
    write(&out.join("scenario.txt"), &scenario.dump())?;
    write(&out.join("summary.csv"), &report::summary_csv(&summary))?;
    write(&out.join("daily.csv"), &report::daily_csv(&metrics))?;
    write(&out.join("artists.csv"), &report::artists_csv(&metrics))?;
    write(&out.join("report.md"), &report::report(scenario, &summary))?;
    Ok(summary)
}

fn suite(args: &Args) -> Result<(), String> {
    std::fs::create_dir_all(&args.out).map_err(|e| format!("{}: {e}", args.out.display()))?;
    let mut scenarios = Vec::new();
    for (name, changes, all) in SUITE {
        let mut scenario = args.scenario.clone();
        let everything: &[(&str, &str)] = if *all { ALL } else { &[] };
        // What the run is named for is applied last, so it wins.
        for (key, value) in everything.iter().chain(*changes) {
            scenario.set(key, value)?;
        }
        scenario.check()?;
        scenarios.push((name.to_string(), scenario));
    }
    // Runs are independent and each is deterministic, so running them on
    // several threads changes nothing but the time it takes.
    let next = std::sync::atomic::AtomicUsize::new(0);
    let results: std::sync::Mutex<Vec<Option<Result<Summary, String>>>> =
        std::sync::Mutex::new(vec![None; scenarios.len()]);
    std::thread::scope(|scope| {
        for _ in 0..args.jobs.min(scenarios.len()) {
            scope.spawn(|| loop {
                let index = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some((name, scenario)) = scenarios.get(index) else {
                    break;
                };
                let result = run_one(scenario, &args.out.join(name));
                eprintln!("finished {name}");
                if let Ok(mut results) = results.lock() {
                    results[index] = Some(result);
                }
            });
        }
    });
    let results = results
        .into_inner()
        .map_err(|_| "a run panicked".to_string())?;
    let mut runs = Vec::new();
    for ((name, _), result) in scenarios.iter().zip(results) {
        runs.push((
            name.clone(),
            result.ok_or_else(|| format!("{name} did not run"))??,
        ));
    }
    write(
        &args.out.join("comparison.csv"),
        &report::comparison_csv(&runs),
    )?;
    write(
        &args.out.join("report.md"),
        &report::suite_report(&args.scenario, &runs),
    )?;
    println!("wrote {}", args.out.join("report.md").display());
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("run") => parse(&args[1..]).and_then(|args| {
            let summary = run_one(&args.scenario, &args.out)?;
            print!("{}", report::summary_csv(&summary));
            eprintln!("wrote {}", args.out.join("report.md").display());
            Ok(())
        }),
        Some("suite") => parse(&args[1..]).and_then(|args| suite(&args)),
        Some("crowd") => {
            print!("{}", supersonic_sim::crowd::sweep(1));
            Ok(())
        }
        Some("defaults") => {
            print!("{}", Scenario::default().dump());
            Ok(())
        }
        _ => {
            eprint!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}
