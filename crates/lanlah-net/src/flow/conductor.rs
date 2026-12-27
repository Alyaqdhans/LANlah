//! Decides how heavy the sounds are that somebody gets.
//!
//! A voice needs next to nothing, but some connections cannot even take that, and then
//! every word comes late or not at all. Whoever has one gets lighter sounds, and everybody
//! else still gets good ones. It does not matter on which side a connection is weak: a
//! queue in front of somebody looks the same as one behind oneself.
//!
//! Whether better sounds fit again can only be found out by sending them. Several people
//! may be behind the same narrow place, so only one of them gets better sounds at a time,
//! and that ends as soon as anybody has more trouble than before. If nobody has, whatever
//! trouble there still is comes from somewhere else, and lighter sounds do not help.

use std::time::{Duration, Instant};

/// How many steps there are between everything and as little as possible.
pub const STEPS: usize = 4;
/// How often to look at everybody who hears something.
pub const LOOK: Duration = Duration::from_millis(100);

/// When packets need this many seconds longer than possible, people begin to interrupt each
/// other.
const LATE: f64 = 0.12;
/// More than this share of lost packets can be heard, even if everything is sent twice.
const LOST: f64 = 0.1;
/// A queue that has shrunk to this share since the last look goes away by itself.
const SHRINKING: f64 = 0.97;
/// How many times in a row there has to be trouble before something is done about it.
const CERTAIN: u32 = 4;
/// How long a change needs to show, in addition to the way there and back.
const SETTLE: Duration = Duration::from_millis(1500);
/// The share of a connection that sounds may take while something else fills it, and the
/// one that better sounds have to stay below.
const SHARE: f64 = 0.35;
const SHARE_BETTER: f64 = 0.25;

/// How long somebody has to get better sounds until that is a success.
const TRIAL: Duration = Duration::from_secs(6);
/// If they seem to fit after this time, everything is sent twice for the rest of it. When
/// that fits as well, there is some room to spare.
const DOUBLED: Duration = Duration::from_millis(1500);
/// They do not fit when packets need this many seconds longer than before, or when this
/// share of them gets lost in addition.
const LATER: f64 = 0.05;
const LOST_MORE: f64 = 0.05;
/// How long to wait before they are tried. Every failure doubles that.
const PATIENCE: Duration = Duration::from_secs(15);
const PATIENCE_MOST: Duration = Duration::from_secs(480);
/// How long to wait for the next step after a success.
const ENCOURAGED: Duration = Duration::from_secs(3);
/// After so much time without trouble, failures are forgotten.
const FORGIVING: Duration = Duration::from_secs(120);
/// The shortest way there and back is forgotten after this time, because routes change.
const MEMORY: Duration = Duration::from_secs(120);
/// So many packets show how many of them get lost.
const SAMPLE: f64 = 60.0;
/// How much is forgotten with every look of trouble that is over.
const FADING: f64 = 0.01;
/// The same for the worst moments of the last while.
const FADING_WORST: f64 = 0.005;

/// How the connection to somebody who hears something is doing.
#[derive(Clone, Copy, Debug)]
pub struct Hearing {
    /// Bits per second that the sounds of every step need. The first step is the best one,
    /// and none of them needs more than the one before.
    pub needs: [f64; STEPS],
    /// How long a packet takes there and back.
    pub round_trip: Duration,
    /// Packets that were sent since the connection was made.
    pub sent: u64,
    /// How many of them never arrived.
    pub lost: u64,
    /// Bytes per second that the connection can take. Only known while something else fills
    /// it.
    pub rate: Option<f64>,
    /// Whether there was something to hear since the last look.
    pub is_active: bool,
}

/// How much trouble a connection has.
#[derive(Clone, Copy, Debug, Default)]
struct Strain {
    /// Seconds that packets need longer than possible.
    late: f64,
    /// Share of the packets that get lost.
    lost: f64,
}

impl Strain {
    /// Whether it is worse than another one by more than this.
    fn exceeds(self, other: Self, late: f64, lost: f64) -> bool {
        self.late > other.late + late || self.lost > other.lost + lost
    }
}

/// Somebody gets better sounds, to find out whether they fit.
#[derive(Clone, Copy, Debug)]
struct Trial {
    /// What they got before.
    step: usize,
    /// How many times in a row somebody had more trouble than before.
    troubles: u32,
}

/// What somebody gets who hears something.
#[derive(Clone, Copy, Debug)]
pub struct Ear {
    step: usize,
    seen: Instant,
    /// How long there was something to hear since the step changed.
    heard: Duration,
    /// Until when the last change may not show yet.
    settled: Instant,

    /// The shortest way there and back, in seconds, in the current and in the previous half
    /// of the time.
    floors: [f64; 2],
    halved: Instant,
    /// Packets that were sent and lost until the last look.
    counts: Option<(u64, u64)>,
    strain: Strain,
    /// How much there was in the worst moments of the last while.
    worst: Strain,
    /// The trouble that there was with lighter sounds as well.
    foreign: Strain,
    /// How many times in a row there was more than that.
    troubles: u32,

    trial: Option<Trial>,
    /// How much trouble there was before a trial, no matter whose.
    before: Strain,
    has_climbed: bool,
    patience: Duration,
}

impl Ear {
    /// For somebody who begins to listen.
    #[must_use]
    pub const fn new(now: Instant) -> Self {
        const NONE: Strain = Strain {
            late: 0.0,
            lost: 0.0,
        };
        Self {
            step: 0,
            seen: now,
            heard: Duration::ZERO,
            settled: now,
            floors: [f64::INFINITY; 2],
            halved: now,
            counts: None,
            strain: NONE,
            worst: NONE,
            foreign: NONE,
            troubles: 0,
            trial: None,
            before: NONE,
            has_climbed: false,
            patience: PATIENCE,
        }
    }

    /// How light the sounds are that they get. The best ones are step 0.
    #[must_use]
    pub const fn step(&self) -> usize {
        self.step
    }

    /// Whether everything should be sent to them twice at the moment.
    #[must_use]
    pub fn is_doubled(&self) -> bool {
        self.trial.is_some() && self.heard >= DOUBLED
    }

    /// Finds out how much trouble there is.
    fn listen(&mut self, now: Instant, hearing: &Hearing) {
        let passed = now.saturating_duration_since(self.seen);
        self.seen = now;
        let counts = (hearing.sent, hearing.lost);
        let before = self.counts.replace(counts).unwrap_or(counts);
        if !hearing.is_active {
            // Whatever is going on, it is not because of the sounds.
            self.troubles = 0;
            return;
        }
        self.heard += passed;

        let trip = hearing.round_trip.as_secs_f64();
        if now.saturating_duration_since(self.halved) > MEMORY / 2 {
            self.floors = [f64::INFINITY, self.floors[0]];
            self.halved = now;
        }
        self.floors[0] = self.floors[0].min(trip);
        let late = trip - self.floors[0].min(self.floors[1]);
        let is_shrinking = late < SHRINKING * self.strain.late;

        let sent = counts.0.saturating_sub(before.0) as f64;
        let lost = counts.1.saturating_sub(before.1) as f64;
        let share = (lost / sent.max(1.0)).min(1.0);
        let weight = 1.0 - (-sent / SAMPLE).exp();
        let lost = self.strain.lost + weight * (share - self.strain.lost);

        self.strain = Strain { late, lost };
        // Right after a change, there still is the trouble that it is supposed to end.
        let kept = if now < self.settled {
            0.0
        } else {
            1.0 - FADING_WORST
        };
        self.worst = Strain {
            late: late.max(kept * self.worst.late),
            lost: lost.max(kept * self.worst.lost),
        };
        self.foreign.late -= FADING * (self.foreign.late - late).max(0.0);
        self.foreign.lost -= FADING * (self.foreign.lost - lost).max(0.0);
        let is_late = late > self.foreign.late + LATE && !is_shrinking;
        // What was lost before the last change does not count any more.
        let least = self.foreign.lost + LOST;
        let is_lossy = lost > least && share > least;
        if is_late || is_lossy || Self::is_heavy(hearing, self.step, SHARE) {
            self.troubles += 1;
        } else {
            self.troubles = 0;
        }
    }

    /// Whether the sounds of a step take more than this share of the connection.
    fn is_heavy(hearing: &Hearing, step: usize, share: f64) -> bool {
        let most = hearing.rate.map(|rate| share * rate * 8.0);
        most.is_some_and(|most| hearing.needs[step] > most)
    }

    /// The next step that needs less.
    fn lighter(&self, hearing: &Hearing) -> Option<usize> {
        let need = hearing.needs[self.step];
        (self.step + 1..STEPS).find(|step| hearing.needs[*step] < need)
    }

    /// The next step that needs more.
    fn heavier(&self, hearing: &Hearing) -> Option<usize> {
        let need = hearing.needs[self.step];
        (0..self.step)
            .rev()
            .find(|step| hearing.needs[*step] > need)
    }

    fn go(&mut self, now: Instant, hearing: &Hearing, step: usize) {
        self.step = step;
        self.heard = Duration::ZERO;
        self.settle(now, hearing);
    }

    /// Does nothing until a change has had enough time to show.
    fn settle(&mut self, now: Instant, hearing: &Hearing) {
        self.settled = now + SETTLE + 2 * hearing.round_trip;
        self.troubles = 0;
    }

    /// Gets lighter sounds, if there are any and it is time for them. Returns whether there
    /// is trouble that this may help against.
    fn relieve(&mut self, now: Instant, hearing: &Hearing) -> bool {
        let Some(step) = self.lighter(hearing).filter(|_| self.troubles > 0) else {
            return false;
        };
        if self.troubles >= CERTAIN && now >= self.settled {
            if self.has_climbed && self.heard < FORGIVING {
                self.lose_heart();
            } else {
                self.patience = PATIENCE;
            }
            // Nobody knows yet how many get lost of the lighter ones.
            self.strain.lost = self.strain.lost.min(self.foreign.lost);
            self.go(now, hearing, step);
        }
        true
    }

    /// The better step that they are ready for.
    fn ready(&self, hearing: &Hearing) -> Option<usize> {
        let step = self.heavier(hearing)?;
        let is_ready = hearing.is_active && self.heard >= self.patience;
        (is_ready && !Self::is_heavy(hearing, step, SHARE_BETTER)).then_some(step)
    }

    fn lose_heart(&mut self) {
        self.patience = (2 * self.patience).min(PATIENCE_MOST);
    }
}

/// Looks at everybody who hears something, and decides what they get from now on. Do this
/// every [`LOOK`].
pub fn conduct(now: Instant, everybody: &mut [(&mut Ear, Hearing)]) {
    for (ear, hearing) in everybody.iter_mut() {
        ear.listen(now, hearing);
    }
    if everybody.iter().any(|(ear, _)| ear.trial.is_some()) {
        judge(now, everybody);
        return;
    }
    let mut is_busy = false;
    for (ear, hearing) in everybody.iter_mut() {
        is_busy |= ear.relieve(now, hearing);
    }
    if !is_busy {
        encourage(now, everybody);
    }
}

/// Lets somebody try better sounds, if anybody is ready for that.
fn encourage(now: Instant, everybody: &mut [(&mut Ear, Hearing)]) {
    let ready = everybody.iter().enumerate();
    let ready = ready.filter_map(|(place, (ear, hearing))| Some((place, ear.ready(hearing)?)));
    // Whoever has the worst sounds goes first.
    let Some((place, step)) = ready.max_by_key(|(_, step)| *step) else {
        return;
    };
    for (ear, _) in everybody.iter_mut() {
        ear.before = ear.worst;
    }
    let (ear, hearing) = &mut everybody[place];
    ear.trial = Some(Trial {
        step: ear.step,
        troubles: 0,
    });
    ear.go(now, hearing, step);
}

/// Finds out whether the better sounds that somebody gets do fit.
fn judge(now: Instant, everybody: &mut [(&mut Ear, Hearing)]) {
    let suffers = |(ear, hearing): &&(&mut Ear, Hearing)| {
        hearing.is_active && ear.strain.exceeds(ear.before, LATER, LOST_MORE)
    };
    let victims = everybody.iter().filter(suffers).count();
    let is_certain = everybody.iter().any(|(ear, hearing)| {
        hearing.is_active && ear.strain.exceeds(ear.before, 2.0 * LATER, 2.0 * LOST_MORE)
    });
    let mut has_failed = false;
    for (ear, hearing) in everybody.iter_mut() {
        let Some(mut trial) = ear.trial.take() else {
            continue;
        };
        if is_certain {
            trial.troubles = CERTAIN;
        } else if victims > 0 || Ear::is_heavy(hearing, ear.step, SHARE) {
            trial.troubles += 1;
        } else {
            trial.troubles = 0;
        }
        if trial.troubles >= CERTAIN {
            has_failed = true;
            ear.lose_heart();
            ear.go(now, hearing, trial.step);
        } else if ear.heard >= TRIAL {
            if ear.troubles > 0 {
                // It is as bad as it was, so something else is behind that.
                ear.foreign = ear.before;
            }
            ear.has_climbed = true;
            ear.settle(now, hearing);
            if ear.heavier(hearing).is_some() {
                ear.heard = ear.patience.saturating_sub(ENCOURAGED);
            }
        } else {
            ear.trial = Some(trial);
        }
    }
    if has_failed {
        for (ear, hearing) in everybody.iter_mut() {
            ear.settle(now, hearing);
            if victims > 1 {
                // They share the narrow place, so they would find out the same.
                ear.heard = Duration::ZERO;
            }
        }
    }
}
