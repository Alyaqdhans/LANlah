//! Lets a sound wait for the pictures that belong to it.
//!
//! The jitter buffer gets there by making everything a little slower or faster. That takes a
//! while, and it only works for voices and tones: rain and applause have nothing that could be
//! repeated. So pauses become longer as well, which nobody hears. Only if the buffer does not get
//! anywhere, there is a soft gap once, instead of pictures and sounds that do not belong
//! together.

/// Something is quiet below this level. Nobody hears it when a pause like that becomes longer.
const QUIET: f32 = 0.004;
/// It has to be quiet for so many blocks before that happens.
const CALM: u32 = 3;
/// So many blocks do not matter.
const CLOSE: i32 = 2;
/// How often it is looked at whether the buffer gets anywhere, in blocks, and by how many blocks
/// it should have changed until then.
const LOOK: u32 = 100;
const PROGRESS: i32 = 3;
/// With fewer blocks than this between both, nobody notices that they do not belong together.
const NOTICEABLE: i32 = 15;

/// What happens with the next block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Next {
    /// It is played.
    Play,
    /// It has to wait, and nothing is heard.
    Rest,
    /// It is played and ends softly, because there is a gap after it.
    End,
    /// Nothing is heard, and only so many of the last milliseconds stay.
    Skip(i32),
    /// It is played and begins softly, because there was a gap before it.
    Begin,
}

/// What a sound waits for after the end of a block.
#[derive(Clone, Copy, Debug)]
enum Gap {
    /// So many blocks of silence.
    Rest(i32),
    Skip,
    Over,
}

/// Decides when a sound rests.
#[derive(Debug, Default)]
pub(crate) struct Rests {
    /// Whether the sound had to wait, and has not caught up again since then.
    is_held: bool,
    /// Blocks in a row that were quiet.
    quiet: u32,
    gap: Option<Gap>,
    /// Blocks since it was looked at last whether the buffer gets anywhere, and how many were
    /// missing then.
    passed: u32,
    missing: i32,
}

impl Rests {
    /// Whether the sound has to wait, or had to until a moment ago.
    pub(crate) const fn is_held(&self) -> bool {
        self.is_held
    }

    /// Decides about the next block. The buffer holds so many milliseconds at the moment. It has
    /// to hold `least`, and it would like to have `usual` itself.
    pub(crate) fn next(&mut self, held: i32, least: i32, usual: i32) -> Next {
        self.is_held |= least > 0;
        if !self.is_held {
            return Next::Play;
        }
        let goal = least.max(usual);
        if let Some(gap) = self.gap.take() {
            let (next, after) = match gap {
                Gap::Rest(1) => (Next::Rest, Some(Gap::Over)),
                Gap::Rest(left) => (Next::Rest, Some(Gap::Rest(left - 1))),
                Gap::Skip => (Next::Skip(goal), Some(Gap::Over)),
                Gap::Over => (Next::Begin, None),
            };
            self.gap = after;
            return next;
        }
        // How many blocks are missing, or how many there are too many of.
        let missing = if held < least {
            (least - held) / 10
        } else {
            (goal - held).min(0) / 10
        };
        if least == 0 && missing > -CLOSE {
            // The buffer goes its own way again.
            *self = Self::default();
            return Next::Play;
        }
        if self.quiet >= CALM && missing > CLOSE {
            return Next::Rest;
        }
        self.passed += 1;
        if self.passed >= LOOK {
            let progress = self.missing.abs() - missing.abs();
            // It changes all the time what it should be.
            let is_stuck = self.missing.signum() == missing.signum() && progress < PROGRESS;
            (self.passed, self.missing) = (0, missing);
            if is_stuck && missing.abs() >= NOTICEABLE {
                let gap = if missing > 0 {
                    Gap::Rest(missing)
                } else {
                    Gap::Skip
                };
                self.gap = Some(gap);
                return Next::End;
            }
        }
        Next::Play
    }

    /// Something was played, and this was its level at most.
    pub(crate) const fn hear(&mut self, level: f32) {
        self.quiet = if level < QUIET { self.quiet + 1 } else { 0 };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A buffer of which so many milliseconds are played, and that gets 10 ms every time. It
    /// `stretches` a tenth of what is heard if it can. Returns what it holds afterwards, for how
    /// many blocks there was nothing to hear although there should have been, and how many
    /// milliseconds were lost.
    fn run(
        rests: &mut Rests,
        held: &mut i32,
        blocks: u32,
        (least, stretches): (i32, bool),
        level: impl Fn(u32) -> f32,
    ) -> (i32, u32, i32) {
        let (mut gaps, mut lost) = (0, 0);
        for block in 0..blocks {
            *held += 10;
            let level = level(block);
            let way = (least.max(40) - *held).signum();
            match rests.next(*held, least, 40) {
                Next::Play | Next::Begin | Next::End => {
                    let more = if stretches && block % 10 == 0 {
                        10 * way
                    } else {
                        0
                    };
                    *held += more - 10;
                    rests.hear(level);
                }
                Next::Rest => gaps += u32::from(level >= QUIET),
                Next::Skip(stays) => {
                    lost += *held - stays;
                    *held = stays;
                }
            }
        }
        (*held, gaps, lost)
    }

    #[test]
    fn whoever_does_not_have_to_wait_is_left_alone() {
        let mut rests = Rests::default();
        for held in [0, 30, 200, 900] {
            rests.hear(0.0);
            assert_eq!(rests.next(held, 0, 80), Next::Play);
        }
        assert!(!rests.is_held());
    }

    #[test]
    fn pauses_become_longer() {
        let (mut rests, mut held) = (Rests::default(), 40);
        // Half a second of words, then half a second without any.
        let words = |block: u32| if block / 50 % 2 == 0 { 0.3 } else { 0.0 };
        let (after, _, lost) = run(&mut rests, &mut held, 300, (1500, true), words);
        assert!((1450..1540).contains(&after), "{after}");
        assert_eq!(lost, 0);
        // The way back takes longer, but nothing gets lost.
        let (after, _, lost) = run(&mut rests, &mut held, 1600, (0, true), words);
        assert!(after < 80, "{after}");
        assert_eq!(lost, 0);
        assert!(!rests.is_held());
    }

    #[test]
    fn there_is_one_gap_if_nothing_else_helps() {
        let (mut rests, mut held) = (Rests::default(), 40);
        let rain = |_| 0.3;
        // Nobody needs a gap as long as the buffer gets there itself.
        let (after, gaps, _) = run(&mut rests, &mut held, 2000, (500, true), rain);
        assert!((480..520).contains(&after) && gaps == 0, "{after}, {gaps}");
        let (after, gaps, _) = run(&mut rests, &mut held, 1000, (1500, false), rain);
        assert!((1470..1540).contains(&after), "{after}");
        assert!((90..110).contains(&gaps), "{gaps}");
        // On the way back, something gets lost.
        let (after, gaps, lost) = run(&mut rests, &mut held, 1000, (0, false), rain);
        assert!(after < 80 && gaps == 0, "{after}, {gaps}");
        assert!((1400..1500).contains(&lost), "{lost}");
        assert!(!rests.is_held());
    }
}
