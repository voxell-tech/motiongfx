//! What a piece of code costs.

use std::any::Any;
use std::time::Instant;

use allocation_counter::AllocationInfo;
use serde::{Deserialize, Serialize};

/// Does something once and returns what it made.
pub type Run = Box<dyn FnMut() -> Box<dyn Any>>;

/// Something users do, of one size.
pub struct Case {
    pub name: String,
    /// What it does, in how many of these: costs are for one.
    pub unit: &'static str,
    pub units: usize,
    /// The case that does the same with a loop written by hand.
    pub floor: Option<String>,
    pub prepare: Box<dyn Fn() -> Run>,
}

impl Case {
    pub fn new<T: 'static, F: FnMut() -> T + 'static>(
        name: impl Into<String>,
        (units, unit): (usize, &'static str),
        prepare: impl Fn() -> F + 'static,
    ) -> Self {
        Self {
            name: name.into(),
            unit,
            units,
            floor: None,
            prepare: Box::new(move || {
                let mut run = prepare();
                Box::new(move || Box::new(run()))
            }),
        }
    }

    pub fn with_floor(mut self, name: String) -> Self {
        self.floor = Some(name);
        self
    }
}

/// What one unit of a case costs.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Cost {
    /// Nearly the same, however busy the computer is. `None` where
    /// they cannot be counted.
    pub instructions: Option<f64>,
    /// Also has the time that memory takes. Depends on the kind of
    /// core, and on who else uses the caches.
    pub cycles: Option<f64>,
    pub nanoseconds: f64,
    pub allocations: f64,
    /// Held by what the case made.
    pub bytes: f64,
}

/// Instructions and cycles of this process so far.
#[cfg(target_vendor = "apple")]
struct Counters;

#[cfg(target_vendor = "apple")]
impl Counters {
    fn new() -> Self {
        Self
    }

    fn read(&mut self) -> Option<[u64; 2]> {
        use std::mem::MaybeUninit;

        let mut usage = MaybeUninit::<libc::rusage_info_v4>::zeroed();
        // SAFETY: the version is the one of the struct, which is
        // valid with nothing but zeros.
        let usage = unsafe {
            let is_read = libc::proc_pid_rusage(
                libc::getpid(),
                libc::RUSAGE_INFO_V4,
                usage.as_mut_ptr().cast(),
            ) == 0;
            is_read.then(|| usage.assume_init())
        }?;
        Some([usage.ri_instructions, usage.ri_cycles])
    }
}

#[cfg(target_os = "linux")]
struct Counters(Option<[perf_event::Counter; 2]>);

#[cfg(target_os = "linux")]
impl Counters {
    fn new() -> Self {
        use perf_event::events::Hardware;

        let counter = |event| {
            let mut counter =
                perf_event::Builder::new().kind(event).build()?;
            counter.enable()?;
            Ok::<_, std::io::Error>(counter)
        };
        let instructions = counter(Hardware::INSTRUCTIONS);
        let cycles = counter(Hardware::CPU_CYCLES);
        Self(instructions.ok().zip(cycles.ok()).map(<[_; 2]>::from))
    }

    fn read(&mut self) -> Option<[u64; 2]> {
        let [instructions, cycles] = self.0.as_mut()?;
        Some([instructions.read().ok()?, cycles.read().ok()?])
    }
}

#[cfg(not(any(target_vendor = "apple", target_os = "linux")))]
struct Counters;

#[cfg(not(any(target_vendor = "apple", target_os = "linux")))]
impl Counters {
    fn new() -> Self {
        Self
    }

    fn read(&mut self) -> Option<[u64; 2]> {
        None
    }
}

/// Long enough that reading the counters does not matter.
const SAMPLE_NANOSECONDS: f64 = 1e6;
const SAMPLES: usize = 7;

impl Cost {
    /// What disturbs a run only ever adds to it, so each number is the
    /// least of a few samples.
    pub fn of(case: &Case) -> Self {
        let mut counters = Counters::new();
        let mut sample = |run: &mut Run, times: usize| {
            let (before, start) = (counters.read(), Instant::now());
            for _ in 0..times {
                std::hint::black_box(run());
            }
            let nanoseconds = start.elapsed().as_nanos() as f64;
            let after = counters.read();
            let counted = after.zip(before).map(|(after, before)| {
                [0, 1].map(|nr| (after[nr] - before[nr]) as f64)
            });
            (counted, nanoseconds)
        };

        let mut run = (case.prepare)();
        // What is only made once is not counted.
        run();
        let mut times = 1;
        loop {
            let (_, nanoseconds) = sample(&mut run, times);
            if nanoseconds >= SAMPLE_NANOSECONDS {
                break;
            }
            let more = SAMPLE_NANOSECONDS / nanoseconds.max(1.0);
            times = (times as f64 * more.clamp(1.5, 100.0)) as usize;
        }
        let samples = (0..SAMPLES)
            .map(|_| sample(&mut run, times))
            .collect::<Vec<_>>();
        let count = (case.units * times) as f64;
        let counted = |nr: usize| {
            let counts = samples.iter().map(|(c, _)| Some((*c)?[nr]));
            let counts = counts.collect::<Option<Vec<_>>>()?;
            counts.into_iter().reduce(f64::min).map(|n| n / count)
        };
        let nanoseconds = samples.iter().map(|(_, n)| *n);

        let units = case.units as f64;
        // Now and then something kept for later grows.
        let memory = (0..3).map(|_| {
            let mut made = None;
            allocation_counter::measure(|| made = Some(run()))
        });
        let memory = memory.collect::<Vec<_>>();
        let least = |of: fn(&AllocationInfo) -> f64| {
            memory.iter().map(of).fold(f64::MAX, f64::min) / units
        };
        Self {
            instructions: counted(0),
            cycles: counted(1),
            nanoseconds: nanoseconds.fold(f64::MAX, f64::min) / count,
            allocations: least(|memory| memory.count_total as f64),
            bytes: least(|memory| memory.bytes_current as f64),
        }
    }
}
