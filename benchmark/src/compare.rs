//! Runs each case in processes of its own, in turn with those of
//! another version, and says what is better and what is worse.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::{env, fs};

use serde::Serialize;
use serde_json::{Value, json};

use crate::measure::{Case, Cost};

const HELP: &str = "\
cargo bench -p PACKAGE -- [CASE]... [OPTIONS]

CASE             only cases with this in their name
--against WHAT   compares with a commit or branch that has this
                 benchmark too, with the release 0.5, or with a
                 program that was built before
--features LIST  what to build that with, separated by commas
--rounds NR      how often each is run (5)
--json           for a program to read
--list           the names of the cases

Fails if anything is worse than what it is compared with.";

#[derive(Default)]
struct Options {
    names: Vec<String>,
    against: Option<String>,
    features: String,
    rounds: usize,
    is_json: bool,
    is_list: bool,
    /// Run by `cargo bench`, and not by `cargo test`.
    is_bench: bool,
    /// The case to measure in this process.
    measure: Option<String>,
}

impl Options {
    fn read() -> Result<Self, String> {
        let mut options = Self {
            rounds: 5,
            ..Self::default()
        };
        let mut words = env::args().skip(1);
        while let Some(word) = words.next() {
            let mut value =
                || words.next().ok_or(format!("{word} what?"));
            match &*word {
                "--bench" => options.is_bench = true,
                "--json" => options.is_json = true,
                "--list" => options.is_list = true,
                "--against" => options.against = Some(value()?),
                "--features" => options.features = value()?,
                "--measure" => options.measure = Some(value()?),
                "--rounds" => {
                    let rounds = value()?.parse::<usize>();
                    options.rounds = rounds
                        .map_err(|error| error.to_string())?
                        .max(1);
                }
                _ if word.starts_with('-') => {
                    return Err(HELP.into());
                }
                _ => options.names.push(word),
            }
        }
        Ok(options)
    }

    fn has(&self, case: &Case) -> bool {
        self.names.is_empty()
            || self.names.iter().any(|name| case.name.contains(name))
    }
}

/// One of the benchmarks of the repository.
pub struct Benchmark {
    pub name: &'static str,
    /// The folder of its package.
    pub package: &'static str,
    /// Where cargo lets benchmarks keep things.
    pub kept: &'static str,
}

pub fn run(
    benchmark: &Benchmark,
    cases: impl IntoIterator<Item = Case>,
) -> ExitCode {
    let cases = cases.into_iter().collect::<Vec<_>>();
    let done = Options::read().and_then(|options| {
        if let Some(name) = &options.measure {
            let mut cases = cases.iter();
            let case = cases.find(|case| case.name == *name);
            let cost = Cost::of(case.ok_or("no such case")?);
            println!("{}", json!(cost));
            return Ok(true);
        }
        if options.is_list {
            cases.iter().for_each(|case| println!("{}", case.name));
            return Ok(true);
        }
        if !options.is_bench {
            // That they still work is all a test can say.
            for case in &cases {
                (case.prepare)()();
            }
            return Ok(true);
        }
        let this = Version {
            name: "now".into(),
            program: env::current_exe().map_err(|e| e.to_string())?,
        };
        match &options.against {
            Some(other) => {
                let features = &options.features;
                let other = benchmark.build(other, features)?;
                compare(&cases, &options, &other, &this)
            }
            None => report(&cases, &options, &this).map(|()| true),
        }
    });
    match done {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(why) => {
            eprintln!("{why}");
            ExitCode::from(2)
        }
    }
}

/// What to look at. The first two depend little enough on what else
/// the computer does to be told from each other.
type Metric = (&'static str, fn(&Cost) -> Option<f64>);

const METRICS: [Metric; 5] = [
    ("instructions", |cost| cost.instructions),
    ("cycles", |cost| cost.cycles),
    ("nanoseconds", |cost| Some(cost.nanoseconds)),
    ("allocations", |cost| Some(cost.allocations)),
    ("bytes", |cost| Some(cost.bytes)),
];

fn sorted(values: impl Iterator<Item = f64>) -> Vec<f64> {
    let mut values = values.collect::<Vec<_>>();
    values.sort_unstable_by(f64::total_cmp);
    values
}

/// The one in the middle for what is counted, and the least for what
/// others disturb.
fn typical(costs: &[Cost], (name, read): Metric) -> Option<f64> {
    let values =
        costs.iter().map(read).collect::<Option<Vec<_>>>()?;
    let values = sorted(values.into_iter());
    Some(match name {
        "cycles" | "nanoseconds" => values[0],
        _ => values[values.len() / 2],
    })
}

fn short(value: f64) -> String {
    match value {
        0.0 => "0".into(),
        ..10.0 => format!("{value:.2}"),
        ..1e5 => format!("{value:.0}"),
        ..1e8 => format!("{:.0} k", value / 1e3),
        _ => format!("{:.0} M", value / 1e6),
    }
}

fn report(
    cases: &[Case],
    options: &Options,
    this: &Version,
) -> Result<(), String> {
    let mut floors = Vec::<(&str, Option<f64>)>::new();
    let mut all = Vec::new();
    if !options.is_json {
        println!(
            "{:<58}{:>13}{:>11}{:>9}{:>9}{:>12}{:>9}",
            "for one",
            "instructions",
            "× by hand",
            "cycles",
            "ns",
            "allocations",
            "bytes",
        );
    }
    let is_floor = |case: &Case| {
        let mut others = cases.iter().filter(|c| options.has(c));
        others.any(|other| other.floor.as_ref() == Some(&case.name))
    };
    for case in cases {
        if !options.has(case) && !is_floor(case) {
            continue;
        }
        let costs = (0..options.rounds)
            .map(|_| this.measure(case))
            .collect::<Result<Vec<_>, _>>()?;
        let of = METRICS.map(|metric| typical(&costs, metric));
        floors.push((&case.name, of[0]));
        let floor = case.floor.as_ref().and_then(|floor| {
            let mut floors = floors.iter();
            floors.find(|(name, _)| name == floor)?.1
        });
        let times =
            of[0].zip(floor).map(|(cost, floor)| cost / floor);
        if options.is_json {
            all.push(json!({
                "case": case.name, "for one": case.unit,
                "times by hand": times, "cost": named(of),
            }));
            continue;
        }
        let shown = |value: Option<f64>| {
            value.map(short).unwrap_or("?".into())
        };
        println!(
            "{:<50}{:>8}{:>13}{:>11}{:>9}{:>9}{:>12}{:>9}",
            case.name,
            case.unit,
            shown(of[0]),
            times.map(|t| format!("{t:.1}")).unwrap_or_default(),
            shown(of[1]),
            shown(of[2]),
            shown(of[3]),
            shown(of[4]),
        );
    }
    if options.is_json {
        println!("{:#}", json!({ "cases": all }));
    }
    Ok(())
}

fn named(values: [Option<f64>; METRICS.len()]) -> Value {
    let names = METRICS.iter().map(|(name, _)| name.to_string());
    names.zip(values.map(|value| json!(value))).collect()
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Verdict {
    Worse,
    Better,
    Same,
}

impl Verdict {
    /// `change` is how much more it is now, as a share, and `least`
    /// what cannot be told from nothing.
    fn of(change: f64, least: f64) -> Self {
        match change {
            _ if change > least => Self::Worse,
            _ if change < -least => Self::Better,
            _ => Self::Same,
        }
    }

    fn word(self) -> &'static str {
        match self {
            Self::Worse => "WORSE:",
            Self::Better => "better:",
            Self::Same => "",
        }
    }
}

/// Whether one number is better now, and by how much. The costs are
/// those of the same rounds.
fn judge(
    before: &[Cost],
    now: &[Cost],
    metric: Metric,
) -> Option<(f64, Verdict)> {
    let old = typical(before, metric)?;
    let new = typical(now, metric)?;
    if old == new {
        return Some((0.0, Verdict::Same));
    }
    let change = new / old - 1.0;
    // How far two runs of the same version are from each other.
    let spread = |costs: &[Cost]| {
        let values = sorted(costs.iter().filter_map(metric.1));
        let (quarter, middle) = (values.len() / 4, values.len() / 2);
        let far = values[values.len() - 1 - quarter];
        (far - values[quarter]) / values[middle]
    };
    let verdict = match metric.0 {
        // Other code around it, and other places in memory, already
        // change it by so much.
        "instructions" => {
            let spread = spread(before).max(spread(now));
            Verdict::of(change, 0.02 + spread)
        }
        "cycles" => {
            // Both runs of a round had the same neighbors.
            let pairs =
                before.iter().zip(now).filter_map(|(a, b)| {
                    Some(metric.1(b)? / metric.1(a)? - 1.0)
                });
            let pairs = sorted(pairs);
            let quarter = pairs.len() / 4;
            let is_sure = pairs.len() >= 5
                && (pairs[quarter] > 0.0
                    || pairs[pairs.len() - 1 - quarter] < 0.0);
            match Verdict::of(change, 0.1) {
                verdict if is_sure => verdict,
                _ => Verdict::Same,
            }
        }
        "nanoseconds" => Verdict::Same,
        _ => Verdict::of(change, 0.01),
    };
    Some((change, verdict))
}

/// Returns whether nothing is worse than it was.
fn compare(
    cases: &[Case],
    options: &Options,
    other: &Version,
    this: &Version,
) -> Result<bool, String> {
    let known = other.cases()?;
    if !cases.iter().any(|case| known.contains(&case.name)) {
        return Err(format!("{} has none of the cases", other.name));
    }
    let mut all = Vec::new();
    let mut count = [0; 3];
    if !options.is_json {
        println!(
            "{:<58}{:>21}{:>9}{:>9}{:>13}{:>9}",
            format!("{} → now, for one", other.name),
            "instructions",
            "",
            "cycles",
            "allocations",
            "bytes",
        );
    }
    for case in cases {
        if !options.has(case) || !known.contains(&case.name) {
            continue;
        }
        let mut costs = [Vec::new(), Vec::new()];
        let (judged, verdict) = loop {
            for round in 0..options.rounds {
                // Neither is always the one that finds a warm cache.
                for nr in [round % 2, 1 - round % 2] {
                    costs[nr].push([other, this][nr].measure(case)?);
                }
            }
            let [before, now] = &costs;
            let judged = METRICS.map(|m| judge(before, now, m));
            let is = |verdict| {
                let mut judged = judged.iter().flatten();
                judged.any(|(_, one)| *one == verdict)
            };
            let verdict = [Verdict::Worse, Verdict::Better]
                .into_iter()
                .find(|verdict| is(*verdict))
                .unwrap_or(Verdict::Same);
            // What looks worse is looked at again.
            let is_again = before.len() > options.rounds;
            if verdict != Verdict::Worse || is_again {
                break (judged, verdict);
            }
        };
        let [before, now] = &costs;
        count[verdict as usize] += 1;
        let of = |costs| METRICS.map(|m| typical(costs, m));
        if options.is_json {
            let verdicts = METRICS.iter().zip(judged);
            let verdicts = verdicts.map(|((name, _), judged)| {
                (name.to_string(), json!(judged.map(|(_, v)| v)))
            });
            all.push(json!({
                "case": case.name, "for one": case.unit,
                "before": named(of(before)), "now": named(of(now)),
                "verdicts": verdicts.collect::<Value>(),
                "verdict": verdict,
            }));
            continue;
        }
        let change = |nr: usize| match judged[nr] {
            Some((change, _)) => format!("{:+.0} %", change * 100.0),
            None => "?".into(),
        };
        // Which numbers say so.
        let words = [Verdict::Worse, Verdict::Better].map(|word| {
            let judged = METRICS.iter().zip(judged);
            let judged = judged.filter(|(_, judged)| {
                judged.is_some_and(|(_, verdict)| verdict == word)
            });
            let names = judged.map(|((name, _), _)| *name);
            let names = names.collect::<Vec<_>>().join(", ");
            match &*names {
                "" => names,
                _ => format!("   {} {names}", word.word()),
            }
        });
        let shown = |costs| of(costs)[0].map(short);
        println!(
            "{:<50}{:>8}{:>21}{:>9}{:>9}{:>13}{:>9}{}",
            case.name,
            case.unit,
            format!(
                "{} → {}",
                shown(before).unwrap_or_default(),
                shown(now).unwrap_or_default(),
            ),
            change(0),
            change(1),
            change(3),
            change(4),
            words.concat(),
        );
    }
    let [worse, better, same] = count;
    if options.is_json {
        let all = json!({
            "against": other.name, "cases": all, "worse": worse,
            "better": better, "same": same,
        });
        println!("{all:#}");
    } else {
        println!("\n{worse} worse, {better} better, {same} the same");
    }
    Ok(worse == 0)
}

/// A program with the cases, built with some version of the library.
struct Version {
    name: String,
    program: PathBuf,
}

/// What a command prints.
fn output(command: &mut Command) -> Result<Vec<u8>, String> {
    let done = command.stderr(Stdio::inherit()).output();
    let done = done.map_err(|e| format!("{command:?}: {e}"))?;
    if !done.status.success() {
        return Err(format!("{command:?} failed"));
    }
    Ok(done.stdout)
}

impl Version {
    fn cases(&self) -> Result<Vec<String>, String> {
        let list = Command::new(&self.program).arg("--list").output();
        let list = list.map_err(|error| error.to_string())?.stdout;
        let list = String::from_utf8_lossy(&list);
        Ok(list.lines().map(String::from).collect())
    }

    fn measure(&self, case: &Case) -> Result<Cost, String> {
        let mut command = Command::new(&self.program);
        let cost = output(command.args(["--measure", &case.name]))?;
        serde_json::from_slice(&cost).map_err(|e| e.to_string())
    }
}

/// The folder of this package.
const HERE: &str = env!("CARGO_MANIFEST_DIR");

impl Benchmark {
    fn build(
        &self,
        what: &str,
        features: &str,
    ) -> Result<Version, String> {
        let program = PathBuf::from(what);
        if program.is_file() {
            return Ok(Version {
                name: what.into(),
                program,
            });
        }
        let kept = Path::new(self.kept);
        let (package, target) = match what {
            "0.5" => {
                (Path::new(HERE).join("release_0_5"), what.into())
            }
            _ => self.check_out(what)?,
        };
        eprintln!("Building {what}");
        let messages = output(
            Command::new(env!("CARGO"))
                .args(["bench", "--no-run", "--bench", self.name])
                .args(["--message-format", "json-render-diagnostics"])
                .arg("--quiet")
                .args(["--features", features])
                .arg("--manifest-path")
                .arg(package.join("Cargo.toml"))
                // To cargo two versions of a package are the same one.
                // In one folder they would replace each other.
                .arg("--target-dir")
                .arg(kept.join("target").join(target)),
        )?;
        let messages = String::from_utf8_lossy(&messages);
        let program = messages.lines().rev().find_map(|line| {
            let message = serde_json::from_str::<Value>(line).ok()?;
            Some(message["executable"].as_str()?.into())
        });
        Ok(Version {
            name: what.into(),
            program: program.ok_or("cargo built no program")?,
        })
    }

    /// The package in a copy of the repository as it was at a commit,
    /// with the cases of now. Also returns the commit's full name.
    fn check_out(
        &self,
        commit: &str,
    ) -> Result<(PathBuf, String), String> {
        let git = |arguments: &[&str]| {
            let mut git = Command::new("git");
            let git = git.arg("-C").arg(HERE).args(arguments);
            let printed = output(git)?;
            let printed = String::from_utf8_lossy(&printed);
            Ok::<_, String>(printed.trim().to_string())
        };
        let commit = format!("{commit}^{{commit}}");
        let commit = git(&["rev-parse", "--verify", &commit])?;
        let to = Path::new(self.kept).join(&commit);
        let here = Path::new(HERE);
        let fail = |error: std::io::Error| error.to_string();
        if !to.join("Cargo.toml").is_file() {
            fs::create_dir_all(&to).map_err(fail)?;
            // The repository can itself be in a folder of another one.
            let folder = git(&["rev-parse", "--show-prefix"])?;
            let folder = folder.trim_end_matches("benchmark/");
            let top = git(&["rev-parse", "--show-toplevel"])?;
            let archive = to.with_extension("tar");
            let mut pack = Command::new("git");
            output(
                pack.args(["-C", &top, "archive", "--output"])
                    .arg(&archive)
                    .arg(format!("{commit}:{folder}")),
            )?;
            let mut unpack = Command::new("tar");
            output(
                unpack.arg("-xf").arg(&archive).arg("-C").arg(&to),
            )?;
            fs::remove_file(&archive).map_err(fail)?;
        }
        let package = Path::new(self.package);
        let root = here.parent().unwrap_or(here);
        let within = package.strip_prefix(root);
        let within = within.map_err(|error| error.to_string())?;
        for folder in
            [Path::new("benchmark"), &within.join("benches")]
        {
            copy(&root.join(folder), &to.join(folder))
                .map_err(fail)?;
        }
        Ok((to.join(within), commit))
    }
}

fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let to = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy(&entry.path(), &to)?;
            continue;
        }
        let new = fs::read(entry.path())?;
        // Only what is new is built again.
        if new != fs::read(&to).unwrap_or_default() {
            fs::write(&to, new)?;
        }
    }
    Ok(())
}
