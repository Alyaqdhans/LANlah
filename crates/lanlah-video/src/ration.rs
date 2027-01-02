//! Decides how coarse every picture has to be.
//!
//! Encoders of graphics adapters can do that themselves, but they need seconds to get used to
//! another number of bits, and a line can become another one within a moment. So they only hear
//! which step to take between two values of a picture. The larger it is, the smaller and coarser
//! the picture gets. How large the last ones were at which step says how large the next one will
//! be.

use std::collections::VecDeque;

use crate::codec::{Content, FINEST, Recipe};

/// The largest step that is taken, and the one to begin with when nothing is known.
pub(crate) const COARSEST: u32 = 49;
const USUAL: u32 = 34;
/// Before the first picture, there are so many tries that nobody sees. They say how large pictures
/// like that are. The first two are this coarse, and the last one is about as coarse as the first
/// picture will be. How much larger that is than the others is different for letters, films and
/// games.
pub(crate) const TRIES: usize = 3;
const ROUGH_TRIES: [u32; 2] = [42, 35];
/// It is only worth it if it is so many steps away from the others.
const WORTH_IT: f32 = 2.0;
/// Whoever does what it is told makes something larger by at least this part with so many steps
/// less, unless there is next to nothing in it.
const PART: f32 = 0.2;
const MANY: f32 = 7.0;
const NOTHING: usize = 3000;
/// Pictures in games have about a half to a quarter of the bits of one that builds on nothing. So as
/// long as nobody knows, they have so much less, as a power of two.
const LESS: f32 = 1.0;
/// Nobody has to wait for a spare picture, and nothing builds on it. So its step is this much
/// larger.
const SPARE: u32 = 3;
/// How much more or less than [usual](loss) gets lost with every step. It depends on what is
/// shown, so it is learned: letters have about 0.7, films 1, and sand in a storm 2. When nobody
/// knows what is shown, it is better to expect little.
const SLOPE: f32 = 1.0;
const SLOPES: (f32, f32) = (0.6, 3.0);
const SLOPE_CAREFUL: f32 = 0.8;
/// What was used too much is made up for within so many seconds.
const REPAY: f32 = 0.25;
/// Bits for so many seconds can be saved for later, as long as nothing happens.
const SAVED: f32 = 0.12;
/// Every picture has at least this share of its bits, and never more than so many times.
const LEAST: f32 = 0.12;
const MOST: f32 = 3.0;
/// A picture that builds on nothing may take the line for so many seconds, and it has at least so
/// many times the bits of others. A page stays, so it is worth more. But if everything moves, it is
/// gone in a moment, and until then, everything that comes after it has to do with less.
const START: f32 = 0.2;
const START_LIVELY: f32 = 0.08;
const LARGER: f32 = 4.0;
/// Pictures only become finer by so many steps at a time, and by a part of what seems to be
/// possible.
const FINER: f32 = 3.0;
const CAREFUL: f32 = 0.6;
/// When something becomes finer that does not move, that costs so many times the bits that a
/// picture has more then that builds on nothing. It may take the line for so many seconds.
const REFINING: f32 = 1.5;
const REFINE: f32 = 0.15;
/// If a picture has more than this share of the bits of one that builds on nothing, it shows
/// something new.
const NEW: f32 = 0.3;
/// Sometimes, everything changes at once, and nobody knows before how large a picture gets. If it
/// is so many times larger than one that builds on nothing may be, everybody sees something sooner
/// when another one is made instead that is at least so many steps coarser. After a spare one,
/// everything would be said a second time.
const WASTE: f32 = 2.0;
const WASTE_SPARE: f32 = 1.0;
const COARSER: u32 = 6;

/// Two times are the same if they differ by less than so many microseconds. Not every encoder
/// returns them exactly.
const SAME: u64 = 100;
/// So many pictures can be inside an encoder. Whatever is older never comes out.
const INSIDE: usize = 16;

/// With a larger step than this, movement falls apart.
const ROUGH: f32 = 42.0;

/// What a picture is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// It builds on nothing.
    Start,
    /// Others will build on it.
    Usual,
    /// Nothing builds on it.
    Spare,
}

/// How much smaller a picture gets with a step, as the power of two, compared to one that nobody
/// can tell from the real thing. The coarser a picture is already, the more gets lost with every
/// further step. That was measured with letters, films and scenery.
fn loss(step: f32) -> f32 {
    let further = step - 22.0;
    (0.06 + 0.003 * further) * further
}

/// The step with which so much is lost.
fn step(loss: f32) -> f32 {
    let root = (0.0036 + 0.012 * loss).max(0.0).sqrt();
    22.0 + (root - 0.06) / 0.006
}

/// How large pictures of a kind are.
#[derive(Clone, Copy, Debug)]
struct Curve {
    /// The step of the last one, and its size in bits, as the power of two.
    step: f32,
    size: f32,
    slope: f32,
}

impl Curve {
    fn new(step: u32, bits: f32) -> Self {
        Self {
            step: step as f32,
            size: size(bits),
            slope: SLOPE,
        }
    }

    /// How large the next one will be, as the power of two.
    fn guess(&self, step: f32) -> f32 {
        self.size - self.slope * (loss(step) - loss(self.step))
    }

    /// The step with which the next one will have so many bits.
    fn solve(&self, bits: f32) -> f32 {
        step(loss(self.step) + (self.size - size(bits)) / self.slope)
    }

    /// One that shows about the same had this step and so many bits.
    fn learn(&mut self, step: u32, bits: f32) {
        let next = Self::new(step, bits);
        let further = (next.step - self.step).abs();
        if further >= 1.0 {
            // The further apart both are, the less it matters that something has changed.
            let slope = (self.size - next.size) / (loss(next.step) - loss(self.step));
            let weight = (further / 10.0).min(0.5);
            self.slope += (slope.clamp(SLOPES.0, SLOPES.1) - self.slope) * weight;
        }
        (self.step, self.size) = (next.step, next.size);
    }
}

/// The size of a picture with so many bits, as the power of two.
fn size(bits: f32) -> f32 {
    bits.max(64.0).log2()
}

/// A picture that is still being encoded.
#[derive(Clone, Copy, Debug)]
struct Pending {
    time: u64,
    kind: Kind,
    step: u32,
    /// How many bits it will probably have.
    bits: f32,
}

/// Decides how coarse every picture has to be.
#[derive(Clone, Debug)]
pub(crate) struct Ration {
    /// Bits per second, and pictures per second that share them.
    bits: f32,
    rate: f32,
    /// Bits that were used too much. If there are fewer than none, some were saved.
    debt: f32,
    /// Seconds that something may be late without anybody noticing, and those for which a picture
    /// that builds on nothing may take the line.
    patience: f32,
    beginning: f32,
    /// When the last picture was taken, in microseconds.
    time: Option<u64>,
    /// Whatever does not move is as fine as with this step already.
    fine: f32,
    /// How large pictures are, as far as that is known.
    start: Option<Curve>,
    usual: Option<Curve>,
    spare: Option<Curve>,
    pending: VecDeque<Pending>,
}

impl Ration {
    pub(crate) const fn of(recipe: Recipe) -> Self {
        let mut ration = Self::new(recipe.bits, recipe.rate as f32);
        ration.suit(recipe);
        ration
    }

    const fn new(bits: u32, rate: f32) -> Self {
        Self {
            bits: bits as f32,
            rate,
            debt: 0.0,
            patience: 0.0,
            beginning: START,
            time: None,
            fine: COARSEST as f32,
            start: None,
            usual: None,
            spare: None,
            pending: VecDeque::new(),
        }
    }

    /// There are so many bits per second from now on, for so many pictures.
    pub(crate) const fn set_budget(&mut self, bits: u32, rate: f32) {
        (self.bits, self.rate) = (bits as f32, rate.max(1.0));
    }

    /// Goes on with another recipe, apart from the bits. If something may arrive later without
    /// anybody noticing, large pictures may take their time.
    pub(crate) const fn suit(&mut self, recipe: Recipe) {
        self.patience = recipe.patience.as_secs_f32();
        self.beginning = match recipe.content {
            Content::Still => START,
            Content::Lively => START_LIVELY,
        };
    }

    /// The step for the [try](TRIES) with this number, if it is worth it. All of them show what the
    /// first picture is going to show, and build on nothing.
    pub(crate) fn plan_try(&self, number: usize) -> Option<u32> {
        if let Some(step) = ROUGH_TRIES.get(number) {
            return Some(*step);
        }
        let known = self.start?;
        let step = known.solve(self.beginning());
        let step = step.round().clamp(FINEST as f32, COARSEST as f32);
        ((step - known.step).abs() > WORTH_IT).then_some(step as u32)
    }

    /// A try had so many bytes with this step. Returns whether the encoder seems to do what it is
    /// told.
    pub(crate) fn learn_try(&mut self, step: u32, bytes: usize) -> bool {
        let next = Curve::new(step, bytes as f32 * 8.0);
        let Some(last) = self.start.replace(next) else {
            return true;
        };
        let larger = next.size - last.size;
        let finer = last.step - next.step;
        if let Some(start) = &mut self.start {
            let slope = larger / (loss(last.step) - loss(next.step));
            start.slope = slope.clamp(SLOPES.0, SLOPES.1);
        }
        finer < MANY || bytes <= NOTHING || larger >= (1.0 + PART).log2()
    }

    /// The bits that a picture of what is shown needs on average, or movement falls apart. That is
    /// known as soon as there were some that build on others.
    pub(crate) fn demand(&self) -> Option<f32> {
        let usual = self.usual?.guess(ROUGH).exp2();
        let spare = self.spare.map(|spare| spare.guess(ROUGH + SPARE as f32));
        Some(spare.map_or(usual, |spare| f32::midpoint(usual, spare.exp2())))
    }

    fn curve(&mut self, kind: Kind) -> &mut Option<Curve> {
        match kind {
            Kind::Start => &mut self.start,
            Kind::Usual => &mut self.usual,
            Kind::Spare => &mut self.spare,
        }
    }

    /// How large pictures are that build on others, as far as that is known.
    fn usual(&self) -> Option<Curve> {
        let guess = |start: Curve| Curve {
            size: start.size - LESS,
            ..start
        };
        self.usual.or_else(|| self.start.map(guess))
    }

    /// The bits that a picture may have that builds on nothing.
    fn beginning(&self) -> f32 {
        let time = self.beginning + self.patience / 2.0;
        self.bits * time.max(LARGER / self.rate)
    }

    /// The bits that the next picture of a kind may have.
    fn allowance(&self, kind: Kind) -> f32 {
        let share = self.bits / self.rate;
        let part = match kind {
            Kind::Start => self.beginning(),
            Kind::Usual | Kind::Spare => share,
        };
        let time = REPAY + self.patience / 2.0;
        let repaid = self.debt / (time * self.rate).max(1.0);
        (part - repaid).clamp(LEAST * share, MOST.max(part / share) * share)
    }

    /// The step at which a picture of this kind probably has so many bits.
    fn step(&self, kind: Kind, bits: f32) -> f32 {
        match kind {
            Kind::Start => {
                let curve = self.start.or(self.usual);
                curve.map_or(USUAL as f32, |curve| curve.solve(bits))
            }
            Kind::Usual | Kind::Spare => {
                // One of both and the next one of the other kind have twice as much together.
                let shift = SPARE as f32;
                match (self.usual(), self.spare) {
                    (None, _) => USUAL as f32,
                    (Some(usual), None) => usual.solve(bits),
                    (Some(usual), Some(spare)) => {
                        let sum =
                            |step: f32| usual.guess(step).exp2() + spare.guess(step + shift).exp2();
                        let (mut low, mut high) = (FINEST as f32, COARSEST as f32);
                        for _ in 0..8 {
                            let middle = f32::midpoint(low, high);
                            if sum(middle) > 2.0 * bits {
                                low = middle;
                            } else {
                                high = middle;
                            }
                        }
                        f32::midpoint(low, high)
                    }
                }
            }
        }
    }

    /// The smallest step for a picture that builds on another one, `turns` turns after the last
    /// one, if everything suggests that it could be this one.
    fn finest(&self, step: f32, turns: f32) -> f32 {
        let mut finest = 0.0_f32;
        if let Some(last) = self.usual.filter(|last| step < last.step) {
            // Whatever becomes finer at once is too large as often as not.
            let finer = ((last.step - step) * CAREFUL).min(FINER * turns);
            finest = (last.step - finer).min(self.fine);
        }
        if let Some(start) = self.start.filter(|_| step < self.fine) {
            let time = REFINE + self.patience / 2.0;
            let bits = (time * self.bits - self.debt).max(0.0) / REFINING;
            let known = start.guess(self.fine).exp2();
            finest = finest.max(start.solve(known + bits).min(self.fine));
        }
        finest
    }

    /// The step for the next picture, which was taken at this time in microseconds.
    pub(crate) fn next(&mut self, time: u64, kind: Kind) -> u32 {
        let mut turns = 1.0;
        if let Some(before) = self.time.replace(time) {
            let passed = time.saturating_sub(before) as f32 / 1e6;
            self.debt = (self.debt - self.bits * passed).max(-SAVED * self.bits);
            turns = (passed * self.rate).max(1.0);
        }
        let bits = self.allowance(kind);
        let mut step = self.step(kind, bits);
        if kind != Kind::Start {
            step = step.max(self.finest(step, turns));
        }
        let shift = if kind == Kind::Spare { SPARE } else { 0 };
        let step = (step.round().max(0.0) as u32 + shift).clamp(FINEST, COARSEST);
        let guess = self.curve(kind).map_or(bits, |curve| {
            let most = 32.0;
            curve.guess(step as f32).min(most).exp2()
        });
        self.debt += guess;
        if self.pending.len() == INSIDE {
            let lost = self.pending.pop_front();
            self.debt -= lost.map_or(0.0, |lost| lost.bits);
        }
        self.pending.push_back(Pending {
            time,
            kind,
            step,
            bits: guess,
        });
        step
    }

    /// Nobody gets the picture that was taken at this time, nor any before it.
    #[cfg(any(windows, test))]
    pub(crate) fn lose(&mut self, time: u64) {
        self.settle(time);
    }

    /// The same, and returns the last one of them.
    fn settle(&mut self, time: u64) -> Option<Pending> {
        let is_it = |pending: &Pending| pending.time.abs_diff(time) < SAME;
        let place = self.pending.iter().position(is_it)?;
        let mut last = None;
        for lost in self.pending.drain(..=place) {
            self.debt -= lost.bits;
            last = Some(lost);
        }
        last
    }

    /// The picture that was taken at this time has so many bytes. Returns whether that is far too
    /// much. Then nobody should get it, and the next one has to build on nothing.
    pub(crate) fn learn(&mut self, time: u64, bytes: usize) -> bool {
        // Whatever is older never came out.
        let Some(Pending { kind, step, .. }) = self.settle(time) else {
            return false;
        };
        let bits = bytes as f32 * 8.0;
        let most = match kind {
            Kind::Start => f32::INFINITY,
            Kind::Usual => WASTE * self.beginning(),
            Kind::Spare => WASTE_SPARE * self.beginning(),
        };
        if bits > most && step + COARSER <= COARSEST {
            // Everything in it is new, so another one that builds on nothing is as large.
            self.start = Some(Curve {
                slope: SLOPE_CAREFUL,
                ..Curve::new(step, bits)
            });
            return true;
        }
        self.debt += bits;
        match self.curve(kind) {
            // Nobody knows whether it shows anything of what the last one did.
            Some(start) if kind == Kind::Start => {
                (start.step, start.size) = (step as f32, size(bits));
            }
            Some(curve) => curve.learn(step, bits),
            none => *none = Some(Curve::new(step, bits)),
        }
        if kind != Kind::Spare {
            let step = step as f32;
            let whole = self.start.map_or(0.0, |start| start.guess(step).exp2());
            let is_new = bits > NEW * whole;
            self.fine = if is_new { step } else { self.fine.min(step) };
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::fidelity::EncodedBy;
    use crate::picture::Size;

    /// What is shown.
    #[derive(Clone, Copy, PartialEq)]
    struct Scene {
        /// Kilobytes that a picture has that builds on nothing, with each of [`STEPS`]. All of
        /// them were measured with a real encoder, 1280 x 720 pixels in HEVC.
        sizes: [f32; 8],
        /// How much of that is left if it builds on the last one, and if it is spare as well.
        usual: f32,
        spare: f32,
    }

    const STEPS: [f32; 8] = [22.0, 26.0, 30.0, 34.0, 38.0, 42.0, 46.0, 49.0];

    /// Sand in the air, so that everything changes all the time.
    const STORM: Scene = Scene {
        sizes: [177.7, 133.5, 90.5, 50.6, 23.1, 7.4, 1.7, 1.0],
        usual: 0.93,
        spare: 0.43,
    };
    /// A page with small letters, on which nothing moves.
    const PAGE: Scene = Scene {
        sizes: [196.7, 168.8, 141.5, 114.5, 88.1, 63.5, 40.7, 26.9],
        usual: 0.001,
        spare: 0.001,
    };
    /// Another page.
    const NEXT_PAGE: Scene = Scene {
        sizes: [190.0, 161.6, 134.8, 107.6, 81.4, 57.4, 35.5, 22.6],
        ..PAGE
    };

    impl Scene {
        /// The size of a picture that builds on nothing.
        fn size(&self, step: f32) -> f32 {
            let place = STEPS.iter().rposition(|known| *known <= step);
            let place = place.unwrap_or(0).min(STEPS.len() - 2);
            let share = (step - STEPS[place]) / (STEPS[place + 1] - STEPS[place]);
            let [low, high] = [self.sizes[place], self.sizes[place + 1]].map(f32::log2);
            (low + (high - low) * share).exp2()
        }
    }

    struct Encoder {
        ration: Ration,
        /// Pictures since the last start, and the time of the next one.
        turn: u32,
        time: u64,
        dice: u32,
        /// What was shown last, and how fine whatever does not move is.
        scene: Scene,
        fine: f32,
        /// Kilobytes of every picture, its step, and whether it built on nothing.
        made: Vec<(f32, u32, bool)>,
        /// Pictures that come out later.
        inside: VecDeque<(u64, f32)>,
    }

    fn recipe(bits: u32, scene: Scene, patience: Duration) -> Recipe {
        Recipe {
            size: Size::new(1280, 720),
            full: Size::new(1280, 720),
            rate: 30,
            bits,
            most: bits,
            content: if scene == STORM {
                Content::Lively
            } else {
                Content::Still
            },
            by: EncodedBy::Adapter,
            has_spares: true,
            patience,
        }
    }

    /// Lets an encoder do its tries with a scene.
    fn look(ration: &mut Ration, scene: Scene) {
        for number in 0..TRIES {
            if let Some(step) = ration.plan_try(number) {
                let bytes = 1000.0 * scene.size(step as f32);
                assert!(ration.learn_try(step, bytes as usize), "{step}");
            }
        }
    }

    impl Encoder {
        fn new(bits: u32, scene: Scene) -> Self {
            let mut ration = Ration::of(recipe(bits, scene, Duration::ZERO));
            // Some tries that nobody sees say how large such a picture is.
            look(&mut ration, scene);
            Self {
                ration,
                turn: 0,
                time: 0,
                dice: 7,
                scene,
                fine: 51.0,
                made: Vec::new(),
                inside: VecDeque::new(),
            }
        }

        /// Encodes so many pictures, one every so many milliseconds. Returns what gets out.
        fn run(&mut self, scene: Scene, count: u32, every: u64) -> &[(f32, u32, bool)] {
            let before = self.made.len();
            for _ in 0..count {
                let kind = match self.turn {
                    0 => Kind::Start,
                    // While hardly anything happens, there are no spare ones.
                    turn if turn % 2 == 1 && every < 40 => Kind::Spare,
                    _ => Kind::Usual,
                };
                self.turn += 1;
                let step = self.ration.next(self.time, kind);
                self.dice = self
                    .dice
                    .wrapping_mul(1_664_525)
                    .wrapping_add(1_013_904_223);
                let luck = 0.85 + (self.dice >> 16) as f32 / 65_536.0 * 0.3;
                let (whole, coarseness) = (scene.size(step as f32), step as f32);
                let size = if kind == Kind::Start || self.scene != scene {
                    whole
                } else if coarseness < self.fine && scene.usual < 0.01 {
                    1.3 * (whole - scene.size(self.fine))
                } else if kind == Kind::Usual {
                    whole * scene.usual
                } else {
                    whole * scene.spare
                };
                if kind != Kind::Spare {
                    let is_new = kind == Kind::Start || self.scene != scene;
                    self.fine = if is_new {
                        coarseness
                    } else {
                        self.fine.min(coarseness)
                    };
                    self.scene = scene;
                }
                let size = luck * size;
                self.inside.push_back((self.time, size));
                // It comes out before the next one goes in, or while that is encoded.
                while self.inside.len() > usize::from(every < 40) {
                    let (time, size) = self.inside.pop_front().unwrap();
                    if self.ration.learn(time, (1000.0 * size) as usize) {
                        // Nobody gets it, nor what builds on it.
                        for (time, _) in self.inside.drain(..) {
                            self.ration.lose(time);
                        }
                        self.turn = 0;
                    } else {
                        self.made.push((size, step, kind == Kind::Start));
                    }
                }
                self.time += every * 1000;
            }
            &self.made[before..]
        }
    }

    /// Kilobits per second of 30 pictures per second.
    fn speed(made: &[(f32, u32, bool)]) -> f32 {
        made.iter().map(|made| 8.0 * made.0).sum::<f32>() * 30.0 / made.len() as f32
    }

    #[test]
    fn the_size_of_a_picture_can_be_guessed() {
        for scene in [STORM, PAGE, NEXT_PAGE] {
            let mut ration = Ration::new(1_000_000, 30.0);
            look(&mut ration, scene);
            let start = ration.start.unwrap();
            for step in [24.0, 28.0, 32.0, 38.0, 44.0] {
                let error = start.guess(step) - size(8000.0 * scene.size(step));
                assert!(error.abs() < 0.8, "{step}: {error}, {start:?}");
                let bits = start.guess(step).exp2();
                assert!((start.solve(bits) - step).abs() < 0.01, "{step}");
            }
        }
    }

    #[test]
    fn a_show_uses_what_there_is() {
        for bits in [400_000, 1_000_000, 4_000_000] {
            let mut encoder = Encoder::new(bits, STORM);
            encoder.run(STORM, 30, 33);
            let made = encoder.run(STORM, 90, 33);
            let used = speed(made) * 1000.0 / bits as f32;
            assert!((0.9..1.1).contains(&used), "{bits}: {used}");
            // It does not go back and forth.
            let steps = made.iter().skip(1).step_by(2).map(|made| made.1);
            let (least, most) = (steps.clone().min().unwrap(), steps.max().unwrap());
            assert!(most - least <= 4, "{bits}: {least} to {most}");
        }
    }

    #[test]
    fn it_knows_what_a_scene_needs() {
        let demand = |scene| {
            let mut encoder = Encoder::new(3_000_000, scene);
            encoder.run(scene, 1, 33);
            assert_eq!(encoder.ration.demand(), None);
            encoder.run(scene, 60, 33);
            encoder.ration.demand().unwrap() / 1000.0
        };
        // Half of the pictures are spare ones, which are smaller.
        let storm = demand(STORM);
        assert!((20.0..50.0).contains(&storm), "{storm}");
        let page = demand(PAGE);
        assert!(page < 3.0, "{page}");
    }

    #[test]
    fn it_follows_the_line_at_once() {
        let mut encoder = Encoder::new(5_000_000, STORM);
        encoder.run(STORM, 90, 33);
        encoder.ration.set_budget(1_000_000, 30.0);
        // Within a quarter of a second, everything fits again.
        let first = speed(encoder.run(STORM, 8, 33));
        assert!(first < 2000.0, "{first}");
        let next = speed(encoder.run(STORM, 30, 33));
        assert!((700.0..1100.0).contains(&next), "{next}");
        encoder.ration.set_budget(4_000_000, 30.0);
        let first = speed(encoder.run(STORM, 10, 33));
        assert!((2000.0..5000.0).contains(&first), "{first}");
        let next = speed(encoder.run(STORM, 30, 33));
        assert!((3500.0..4500.0).contains(&next), "{next}");
        // Ten changes in a second do not do any harm either.
        let mut sum = 0.0;
        let mut told = 0.0;
        for turn in 0..60 {
            let bits = [1.0, 1.3, 1.7, 2.2, 2.8, 1.5][turn % 6];
            encoder.ration.set_budget((bits * 1e6) as u32, 30.0);
            sum += speed(encoder.run(STORM, 3, 33));
            told += bits * 1000.0;
        }
        assert!((0.9..1.1).contains(&(sum / told)), "{}", sum / told);
    }

    #[test]
    fn a_new_page_does_not_block_the_line() {
        let mut encoder = Encoder::new(3_000_000, PAGE);
        let (size, _, is_start) = encoder.run(PAGE, 1, 120)[0];
        // It takes the line for a fifth of a second.
        assert!(is_start && (50.0..90.0).contains(&size), "{size}");
        // As long as nothing happens, it gets sharper and sharper, but never too much at once.
        let made = encoder.run(PAGE, 20, 120);
        assert!(made.iter().all(|made| made.0 < 80.0), "{made:?}");
        assert!(made.last().unwrap().1 <= FINEST, "{made:?}");
        // The first try of the next page is as fine, and so large that nobody gets it. The second
        // one fits.
        assert_eq!(encoder.run(NEXT_PAGE, 1, 40), []);
        let (size, step, is_start) = encoder.run(NEXT_PAGE, 1, 120)[0];
        assert!(is_start && (40.0..100.0).contains(&size), "{size}");
        assert!(step > FINEST + COARSER, "{step}");
        let made = encoder.run(NEXT_PAGE, 5, 120);
        assert!(made.iter().all(|made| !made.2 && made.0 < 80.0), "{made:?}");
        // It is sharp after half a second.
        assert!(made.iter().any(|made| made.1 < 26), "{made:?}");
    }

    #[test]
    fn where_everything_moves_nothing_pays_for_the_first_picture() {
        let first = |scene| Encoder::new(6_000_000, scene).run(scene, 1, 120)[0].0;
        // A page may take the line for longer.
        let (storm, page) = (first(STORM), first(PAGE));
        assert!((80.0..120.0).contains(&storm), "{storm}");
        assert!(page > 1.3 * storm, "{storm}, {page}");
        // The next ones are not much coarser than all those later on.
        let mut encoder = Encoder::new(6_000_000, STORM);
        let steps = encoder.run(STORM, 40, 33).iter().skip(2).step_by(2);
        let steps: Vec<_> = steps.map(|made| made.1).collect();
        let last = *steps.last().unwrap();
        assert!(steps.iter().all(|step| *step <= last + 4), "{steps:?}");
    }

    #[test]
    fn whoever_does_not_mind_gets_better_pictures() {
        let first = |patience| {
            let mut encoder = Encoder::new(1_000_000, PAGE);
            let patience = Duration::from_millis(patience);
            encoder.ration.suit(recipe(1_000_000, PAGE, patience));
            encoder.run(PAGE, 1, 120)[0]
        };
        let (quick, patient) = (first(0), first(1000));
        assert!(patient.0 > 2.0 * quick.0, "{quick:?}, {patient:?}");
        assert!(patient.1 + COARSER < quick.1, "{quick:?}, {patient:?}");
    }

    #[test]
    fn it_notices_who_does_not_listen() {
        let listens = |coarse, fine| {
            let mut ration = Ration::new(1_000_000, 30.0);
            let [first, second] = ROUGH_TRIES;
            // The first one alone says nothing about it.
            assert!(ration.learn_try(first, coarse));
            ration.learn_try(second, fine)
        };
        assert!(listens(20_000, 45_000));
        assert!(!listens(20_000, 20_300));
        assert!(!listens(45_000, 20_000));
        // Neither do empty pictures.
        assert!(listens(900, 950));
    }

    #[test]
    fn whatever_never_comes_out_does_not_count() {
        let mut ration = Ration::new(1_000_000, 30.0);
        for number in 0..100_u64 {
            ration.next(number * 33_333, Kind::Usual);
        }
        assert_eq!(ration.pending.len(), INSIDE);
        // The last one tells that all before it are lost. Some encoders are not exact.
        assert!(!ration.learn(99 * 33_333 + 5, 4000));
        assert!(ration.pending.is_empty());
        // What was meant for them is not saved for ever.
        ration.next(100 * 33_333, Kind::Usual);
        assert!(ration.debt >= -SAVED * ration.bits, "{}", ration.debt);
    }
}
