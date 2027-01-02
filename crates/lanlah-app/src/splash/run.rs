//! What the ball of the logo does while LANlah opens.
//!
//! It falls in from above and draws the line, which bends under it and goes on to the others.
//! Then the logo is complete. As long as there is no window, the ball knocks on the line, and the
//! line carries that away in both directions. Once the window is there, the plate opens into it,
//! and the ball jumps to where the window begins. It takes the line along, and draws the window
//! with it.
//!
//! Everything in here only depends on the time. A slow computer sees fewer pictures of the same.

use std::f32::consts::{FRAC_PI_2, PI};

use iced::{Point, Rectangle, Vector};

use super::paint::Ball;

// The logo as in `assets/icon/lanlah.svg`, as shares of its plate.
const WALL: f32 = 306.0 / 944.0;
const FLOOR: f32 = 708.0 / 944.0;
const BEND: f32 = 150.0 / 944.0;
const LINE: f32 = 66.0 / 944.0;
const BALL: f32 = 106.0 / 944.0;
const HOME: f32 = 624.0 / 944.0;
/// How round the plate is.
pub(super) const ROUND: f32 = 212.0 / 944.0;
/// How far the middle of the ball is from the middle of the line it lies on.
const APART: f32 = BALL + LINE / 2.0;

// All of the following is counted in plates and seconds.

/// How strongly everything falls.
const PULL: f32 = 10.5;
/// Where the ball comes in, and how fast it is there.
const ENTERS: f32 = -0.04;
const SPEED: f32 = 0.7;
/// How wide the bend is while the ball goes through it.
const OPEN: f32 = 0.31;
/// What takes the ball to its place on the line, and what slows it down there.
const HOLD: f32 = 200.0;
const BRAKE: f32 = 16.0;
/// From here on in the bend, the ball bounces off when it has to go somewhere else.
const DEEP: f32 = 0.35;
/// How far the line goes on ahead of the ball, and how fast it is when the ball stays behind.
const AHEAD: f32 = 0.02;
const FLOW: f32 = 4.2;
/// When the ball has come to rest.
const RESTS: f32 = 0.86;
/// When all of it has been there once, and the ball crouches, from where it can jump well.
pub(super) const ONCE: f32 = RESTS + 0.6 * CROUCH;
/// The steps in which its way there is worked out.
const STEP: f32 = 1.0 / 1000.0;

/// The ball crouches, is in the air, and lands again.
const CROUCH: f32 = 0.17;
const HEIGHT: f32 = 0.27;
const SETTLE: f32 = 0.44;
/// How far the line gives way when the ball crouches, and when it lands.
const PRESS: f32 = 0.02;
const DIP: f32 = 0.052;
/// How long the line takes for one movement, and how soon it is calm again.
const BEAT: f32 = 0.125;
const CALM: f32 = 8.5;
/// How fast a wave runs along the line, how far it comes, and how broad the ball presses.
const WAVE: f32 = 3.1;
const FAR: f32 = 1.1;
const BROAD: f32 = 0.026;

/// How long the ball takes to the window, how long the plate takes to open, and how much of that
/// its upper and lower side wait.
pub(super) const JUMP: f32 = 0.52;
pub(super) const OPENS: f32 = 0.34;
const LATER: f32 = 0.05;
/// How strongly the ball pushes itself off, in plates per second.
const KICK: f32 = 4.4;
/// How soon the line has caught up with it if it was in the air, and how soon the piece on its
/// other side is gone.
const CATCH: f32 = 0.13;
const DRAW_IN: f32 = 0.22;
/// The distance between two points of the line, in dots.
const GRAIN: f32 = 4.0;

/// The line for one width of its bend. Places on it are counted from the upper side of the plate.
#[derive(Clone, Copy)]
struct Track {
    bend: f32,
}

impl Track {
    const fn before(self) -> f32 {
        FLOOR - self.bend
    }

    fn around(self) -> f32 {
        self.bend * FRAC_PI_2
    }

    /// The place below something on the floor.
    fn below(self, x: f32) -> f32 {
        self.before() + self.around() + x - WALL - self.bend
    }

    /// A point of the line, and the direction to the side of the ball.
    fn at(self, place: f32) -> (Point, Vector) {
        let turned = (place - self.before()) / self.bend;
        if turned <= 0.0 {
            return (Point::new(WALL, place), Vector::new(1.0, 0.0));
        }
        if turned >= FRAC_PI_2 {
            let x = place - self.before() - self.around() + WALL + self.bend;
            return (Point::new(x, FLOOR), Vector::new(0.0, -1.0));
        }
        let (sin, cos) = turned.sin_cos();
        let middle = Point::new(WALL + self.bend, FLOOR - self.bend);
        let side = Vector::new(cos, -sin);
        (middle + side * -self.bend, side)
    }
}

/// Where the ball is while it comes in.
#[derive(Clone, Copy)]
struct Fall {
    /// Where it touches the line.
    place: f32,
    /// On the floor, that is known more exactly.
    x: Option<f32>,
    speed: f32,
}

/// The way of the ball until there is a window.
pub(super) struct Run {
    falls: Vec<Fall>,
    /// When it has left the bend.
    past: f32,
}

/// How everything is at some moment, in plates.
pub(super) struct Pose {
    /// The line from its beginning to where it has come so far.
    pub(super) line: Vec<Point>,
    /// The point of it at which the ball lies, or over which it is.
    touches: usize,
    pub(super) ball: Point,
    speed: Vector,
    pub(super) way: Vector,
    pub(super) stretch: f32,
    /// Whether the ball lies on the line and can push itself off, and whether it is in the air.
    lies: bool,
    is_up: bool,
}

impl Run {
    pub(super) fn new() -> Self {
        let track = Track { bend: OPEN };
        let mut falls = Vec::with_capacity((RESTS / STEP) as usize + 2);
        let (mut place, mut speed, mut x) = (ENTERS, SPEED, None);
        let mut past = 0.0;
        for step in 0..=(RESTS / STEP) as usize {
            falls.push(Fall { place, x, speed });
            if let Some(x) = &mut x {
                speed += (-HOLD).mul_add(*x - HOME, -BRAKE * speed) * STEP;
                *x += speed * STEP;
                continue;
            }
            let turned = ((place - track.before()) / track.bend).max(0.0);
            speed += PULL * turned.cos() * STEP;
            // On the inside of the bend, the ball has a shorter way than the line.
            let longer = if turned > 0.0 {
                track.bend / (track.bend - APART)
            } else {
                1.0
            };
            place += speed * STEP * longer;
            if turned >= FRAC_PI_2 {
                x = Some(WALL + track.bend);
                past = step as f32 * STEP;
            }
        }
        Self { falls, past }
    }

    /// How it all is after some seconds. The line begins this far above the plate, and ends this
    /// far from its left side.
    pub(super) fn at(&self, time: f32, above: f32, until: f32) -> Pose {
        let since = time - self.past;
        let bend = if since < 0.0 {
            OPEN
        } else {
            // It goes a little too far before it stays.
            let swing = (-9.0 * since).exp() * (11.0 * since).cos();
            (OPEN - BEND).mul_add(swing, BEND)
        };
        let track = Track { bend };
        let fall = self.falls[((time / STEP) as usize).min(self.falls.len() - 1)];
        let place = fall.x.map_or(fall.place, |x| track.below(x));
        let tip = if since < 0.0 {
            place + AHEAD
        } else {
            let gone = track.below(WALL + OPEN) + AHEAD + since * FLOW;
            gone.min(track.below(until))
        };
        let knock = Knock::at(time - RESTS);
        let home = track.below(HOME);
        // The ball does not press on a single point, so waves have no corners.
        let gives = |at: f32| {
            let part = |step: i8| {
                let away = f32::from(step).mul_add(BROAD, at - home).abs();
                Knock::at(time - RESTS - away / WAVE).dip * (-away / FAR).exp()
            };
            (-2..=2).map(part).sum::<f32>() / 5.0
        };
        let mut line = Vec::new();
        let mut touches = 0;
        let mut at = -above;
        while at < tip {
            let (point, side) = track.at(at);
            if at <= place {
                touches = line.len();
            }
            line.push(point + side * -gives(at));
            at += 0.0125;
        }
        let (point, side) = track.at(tip.max(-above));
        line.push(point + side * -gives(tip));

        let (point, side) = track.at(place);
        let turned = (place - track.before()) / track.bend;
        let is_up = knock.height > 0.004;
        let dip = Vector::new(0.0, gives(home) - knock.height);
        let flat = BALL * (1.0 - knock.stretch.min(1.0));
        let speed = if fall.x.is_some() {
            Vector::new(fall.speed, knock.speed)
        } else {
            Vector::new(side.y.abs(), side.x) * fall.speed
        };
        let fast = fall.speed.abs() * 0.022;
        let (way, stretch) = if time < RESTS {
            (unit(speed), 1.0 + fast)
        } else {
            (Vector::new(0.0, 1.0), knock.stretch)
        };
        Pose {
            line,
            touches,
            ball: point + side * APART + dip + Vector::new(0.0, flat),
            speed,
            way,
            stretch,
            lies: !is_up && turned > DEEP,
            is_up,
        }
    }
}

/// The ball knocking on the line, some seconds after it has begun with that.
#[derive(Clone, Copy, Default)]
struct Knock {
    /// How far the line gives way below it.
    dip: f32,
    /// How high the ball is above that.
    height: f32,
    speed: f32,
    stretch: f32,
}

impl Knock {
    fn at(time: f32) -> Self {
        let calm = Self {
            stretch: 1.0,
            ..Self::default()
        };
        if time <= 0.0 {
            return calm;
        }
        let up = (2.0 * PULL * HEIGHT).sqrt();
        let flight = 2.0 * up / PULL;
        let all = CROUCH + flight + SETTLE;
        let turn = (time / all).floor();
        let time = turn.mul_add(-all, time);
        // What the last landing has left behind.
        let ring = |since: f32| DIP * (-CALM * since).exp() * (PI * since / BEAT).sin();
        let lands = CROUCH + flight;
        let before = if turn > 0.0 { ring(time + SETTLE) } else { 0.0 };
        if time < CROUCH {
            let share = (PI * time / CROUCH).sin().max(0.0);
            // It goes down slowly and comes up quickly.
            let press = (FRAC_PI_2 * share).sin().powi(2) * PRESS;
            return Self {
                dip: press + before,
                stretch: 1.0 - 0.07 * share,
                ..calm
            };
        }
        if time < lands {
            let air = time - CROUCH;
            let speed = PULL.mul_add(air, -up);
            let flick = -PRESS * 0.55 * (-14.0 * air).exp() * (PI * air / BEAT).sin();
            return Self {
                dip: flick + before,
                height: up.mul_add(air, -0.5 * PULL * air * air),
                speed,
                stretch: 1.0 + 0.075 * (speed / up).powi(2),
            };
        }
        let since = time - lands;
        let flat = (-13.0 * since).exp() * (PI * since / BEAT).sin();
        Self {
            dip: ring(since),
            stretch: 1.0 - 0.2 * flat.max(-0.2),
            ..calm
        }
    }
}

/// Where the plate is on the screen, and whether the logo is mirrored.
#[derive(Clone, Copy)]
pub(super) struct Plate {
    pub(super) middle: Point,
    pub(super) size: f32,
    pub(super) mirrored: bool,
}

impl Plate {
    pub(super) fn area(&self) -> Rectangle {
        let half = self.size / 2.0;
        Rectangle {
            x: self.middle.x - half,
            y: self.middle.y - half,
            width: self.size,
            height: self.size,
        }
    }

    fn turn(&self, way: Vector) -> Vector {
        let x = if self.mirrored { -way.x } else { way.x };
        Vector::new(x, way.y)
    }

    fn place(&self, point: Point) -> Point {
        let off = Vector::new(point.x - 0.5, point.y - 0.5);
        self.middle + self.turn(off) * self.size
    }
}

/// What there is to paint, in dots.
#[derive(Default)]
pub(super) struct Shapes {
    /// Up to two pieces of line: the points, and how thick it is there to both sides.
    pub(super) lines: [Vec<(Point, f32)>; 2],
    pub(super) ball: Option<Ball>,
    /// How much of the color of the line the ball has taken on.
    pub(super) soaked: f32,
}

impl Pose {
    pub(super) fn shapes(&self, plate: &Plate) -> Shapes {
        let half = LINE * plate.size / 2.0;
        let line = self.line.iter().map(|point| (plate.place(*point), half));
        Shapes {
            lines: [line.collect(), Vec::new()],
            ball: Some(Ball {
                middle: plate.place(self.ball),
                radius: BALL * plate.size,
                way: plate.turn(self.way),
                stretch: self.stretch,
            }),
            soaked: 0.0,
        }
    }
}

/// The logo as everybody knows it, for whoever does not like it when things move.
pub(super) fn still(plate: &Plate) -> Shapes {
    let track = Track { bend: BEND };
    let (from, until) = (-0.2, track.below(1.2));
    let count = ((until - from) / 0.0125) as usize;
    let half = LINE * plate.size / 2.0;
    let line = (0..=count).map(|step| {
        let at = from + (until - from) * step as f32 / count as f32;
        (plate.place(track.at(at).0), half)
    });
    Shapes {
        lines: [line.collect(), Vec::new()],
        ball: Some(Ball {
            middle: plate.place(Point::new(HOME, FLOOR - APART)),
            radius: BALL * plate.size,
            way: Vector::new(1.0, 0.0),
            stretch: 1.0,
        }),
        soaked: 0.0,
    }
}

/// The way of the ball to where the window begins, with the line behind it.
pub(super) struct Jump {
    /// Both pieces of the line, from their far ends to where the ball lay, and on to the ball.
    /// The first one goes all the way with it.
    ropes: [Vec<Point>; 2],
    /// Whether the ball lay on the line, which sticks to it then.
    sticks: bool,
    from: Point,
    to: Point,
    speed: Vector,
    fall: f32,
    /// How thick the line is to both sides, and how large the ball is: now, and at the end.
    half: (f32, f32),
    radius: (f32, f32),
}

impl Jump {
    /// Sets off from a pose. `line` and `ball` are half of how thick they are at the end.
    pub(super) fn new(pose: &Pose, plate: &Plate, to: Point, line: f32, ball: f32) -> Self {
        let from = plate.place(pose.ball);
        let (behind, ahead) = pose.line.split_at(pose.touches + 1);
        let touches = behind.last().copied().unwrap_or(pose.ball);
        let rope = |points: &mut dyn Iterator<Item = &Point>| {
            let points = points.map(|point| plate.place(*point));
            points.chain([from]).collect()
        };
        let ropes = [
            rope(&mut behind.iter()),
            rope(&mut ahead.iter().rev().chain([&touches])),
        ];
        let mut speed = plate.turn(pose.speed) * plate.size;
        if pose.lies {
            speed.y = -KICK * plate.size;
        }
        let fall = 2.0 * (to.y - from.y - speed.y * JUMP) / (JUMP * JUMP);
        Self {
            ropes,
            sticks: !pose.is_up,
            from,
            to,
            speed,
            fall,
            half: (LINE * plate.size / 2.0, line),
            radius: (BALL * plate.size, ball),
        }
    }

    /// Where the ball is, and how fast.
    fn ball(&self, time: f32) -> (Point, Vector) {
        let share = (time / JUMP).clamp(0.0, 1.0);
        let time = share * JUMP;
        let across = (self.to.x - self.from.x) / JUMP;
        let own = self.speed.x - across;
        let left = 1.0 - share;
        let x = self.from.x + across * time + own * time * left.powi(3);
        let y = self.from.y + self.speed.y * time + 0.5 * self.fall * time * time;
        let speed = Vector::new(
            across + own * left * left * (1.0 - 4.0 * share),
            self.speed.y + self.fall * time,
        );
        (Point::new(x, y), speed)
    }

    pub(super) fn at(&self, time: f32) -> Shapes {
        let share = (time / JUMP).clamp(0.0, 1.0);
        let steps = (share * 60.0).ceil().max(1.0) as usize;
        let flown = |step: usize| self.ball(time * step as f32 / steps as f32).0;
        let flown: Vec<Point> = (1..=steps).map(flown).collect();
        let half = self.half.0 + (self.half.1 - self.half.0) * smooth(share * 1.05);
        let rest = self.rest(time);
        let rope = |rope: &[Point], goes_along: bool| {
            let way: Vec<Point> = rope.iter().chain(&flown).copied().collect();
            let known = measure(&way);
            // Where the ball lay, and where it is now.
            let (lay, now) = (known[rope.len() - 2], known[known.len() - 1]);
            let caught = if self.sticks {
                1.0
            } else {
                smooth(time / CATCH)
            };
            let head = lay + (now - lay) * caught;
            let end = if goes_along {
                (now + rest) * share.powf(1.9)
            } else {
                (lay + (now - lay) * 0.6) * smooth(time / DRAW_IN)
            };
            if head < end + 1.0 || (!goes_along && time >= DRAW_IN) {
                return Vec::new();
            }
            let points = relax(cut(&way, &known, end, head), (time * 480.0) as usize);
            let known = measure(&points);
            let point = (known[known.len() - 1] * 0.4).clamp(20.0, 160.0);
            // Its end is thin, like that of a stroke with a pen.
            let pointed = smooth(share * 12.0);
            let thin = known.iter().map(|at| {
                let thin = ((at + 2.0) / point).min(1.0);
                half * (1.0 - pointed * (1.0 - thin))
            });
            points.iter().copied().zip(thin).collect()
        };
        let lines = [rope(&self.ropes[0], true), rope(&self.ropes[1], false)];
        let (middle, speed) = self.ball(time);
        let fast = speed.x.hypot(speed.y) / (self.radius.0 * 90.0);
        Shapes {
            lines,
            ball: Some(Ball {
                middle,
                radius: self.radius.0 + (self.radius.1 - self.radius.0) * share.powf(1.6),
                way: unit(speed),
                stretch: 1.0 + fast.min(0.22) * smooth(share * 6.0) * smooth((1.0 - share) * 9.0),
            }),
            soaked: smooth((share - 0.3) / 0.6),
        }
    }

    /// How long the way still is.
    fn rest(&self, time: f32) -> f32 {
        let steps = 24;
        let at = |step: usize| {
            let share = step as f32 / steps as f32;
            self.ball(time + (JUMP - time).max(0.0) * share).0
        };
        (0..steps).map(|step| at(step).distance(at(step + 1))).sum()
    }
}

/// The plate on its way to a window: first it becomes wide, then high. Returns where it is and
/// how round.
pub(super) fn open(plate: Rectangle, window: Rectangle, time: f32, round: f32) -> (Rectangle, f32) {
    let wide = pour(time / (OPENS - LATER));
    let high = pour((time - LATER) / (OPENS - LATER));
    let mix = |from: f32, to: f32, share: f32| (to - from).mul_add(share, from);
    let area = Rectangle {
        x: mix(plate.x, window.x, wide),
        y: mix(plate.y, window.y, high),
        width: mix(plate.width, window.width, wide),
        height: mix(plate.height, window.height, high),
    };
    (area, mix(plate.width * ROUND, round, wide.min(high)))
}

/// Sets off gently, is quick, and takes its time at the end.
fn pour(share: f32) -> f32 {
    /// Where two curves meet with the same speed, and how steep the second one is.
    const MEET: f32 = 0.2;
    const LEFT: f32 = 3.0;

    let share = share.clamp(0.0, 1.0);
    let height = MEET * LEFT / (MEET * LEFT + 2.0 * (1.0 - MEET));
    if share < MEET {
        return height * (share / MEET).powi(2);
    }
    1.0 - (1.0 - height) * ((1.0 - share) / (1.0 - MEET)).powf(LEFT)
}

/// From 0 to 1, gently at both ends.
pub(super) fn smooth(share: f32) -> f32 {
    let share = share.clamp(0.0, 1.0);
    share * share * (3.0 - 2.0 * share)
}

fn unit(way: Vector) -> Vector {
    let length = way.x.hypot(way.y);
    if length < 1e-4 {
        return Vector::new(0.0, 1.0);
    }
    way * (1.0 / length)
}

/// How far every point is from the first one along the way.
fn measure(points: &[Point]) -> Vec<f32> {
    let mut far = 0.0;
    let mut last = points.first().copied().unwrap_or_default();
    let all = points.iter().map(|point| {
        far += last.distance(*point);
        last = *point;
        far
    });
    all.collect()
}

/// The part of a way between two distances from its beginning, with points at equal distances.
fn cut(points: &[Point], known: &[f32], from: f32, to: f32) -> Vec<Point> {
    let count = ((to - from) / GRAIN).ceil().max(1.0) as usize;
    let mut next = 1;
    let part = (0..=count).map(|step| {
        let at = from + (to - from) * step as f32 / count as f32;
        while next + 1 < known.len() && known[next] < at {
            next += 1;
        }
        let (before, after) = (known[next - 1], known[next]);
        let share = ((at - before) / (after - before).max(1e-3)).clamp(0.0, 1.0);
        points[next - 1] + (points[next] - points[next - 1]) * share
    });
    part.collect()
}

/// Pulls a line tight, so that its corners become round. Its ends stay where they are.
fn relax(mut points: Vec<Point>, times: usize) -> Vec<Point> {
    for _ in 0..times {
        let mut before = points[0];
        for index in 1..points.len().saturating_sub(1) {
            let (own, after) = (points[index], points[index + 1]);
            points[index] = Point::new(
                0.25f32.mul_add(before.x + after.x, 0.5 * own.x),
                0.25f32.mul_add(before.y + after.y, 0.5 * own.y),
            );
            before = own;
        }
    }
    points
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLATE: Plate = Plate {
        middle: Point::new(600.0, 400.0),
        size: 176.0,
        mirrored: false,
    };
    const PICTURE: f32 = 1.0 / 120.0;

    fn times(until: f32) -> impl Iterator<Item = f32> {
        (0..(until / PICTURE) as usize).map(|picture| picture as f32 * PICTURE)
    }

    #[test]
    fn it_becomes_the_logo() {
        let pose = Run::new().at(RESTS, 0.1, 1.1);
        assert!(pose.ball.distance(Point::new(HOME, FLOOR - APART)) < 0.004);
        let has = |x: f32, y: f32| {
            let wanted = Point::new(x, y);
            pose.line.iter().any(|point| point.distance(wanted) < 0.012)
        };
        assert!(has(WALL, 0.0) && has(WALL, 0.5), "the wall");
        assert!(has(0.6, FLOOR) && has(1.0, FLOOR), "the floor");
        assert!(!has(WALL, FLOOR), "the bend is round");
    }

    #[test]
    fn it_sets_off_from_the_line_once_all_of_it_has_been_there() {
        let pose = Run::new().at(ONCE, 0.1, 1.1);
        assert!(pose.lies && !pose.is_up && pose.ball.x > HOME - 0.01);
        assert!(pose.line.last().unwrap().x > 1.0, "the line is complete");
        // Nobody waits any longer than that.
        assert!((RESTS..1.0).contains(&ONCE));
    }

    #[test]
    fn the_ball_never_goes_through_the_line() {
        let run = Run::new();
        for time in times(4.0) {
            let pose = run.at(time, 0.3, 1.3);
            let far = pose.line.iter().map(|point| point.distance(pose.ball));
            let far = far.fold(f32::INFINITY, f32::min);
            // Where it is pressed flat, it is closer.
            assert!(far > APART * 0.78, "{time}: {far}");
            assert!((-0.2..=0.95).contains(&pose.ball.x), "{time}");
        }
    }

    #[test]
    fn nothing_jumps_from_one_picture_to_the_next() {
        let run = Run::new();
        let mut before = run.at(0.0, 0.1, 1.1);
        for time in times(4.0).skip(1) {
            let now = run.at(time, 0.1, 1.1);
            let far = now.ball.distance(before.ball);
            assert!(far < 0.045, "the ball at {time}: {far}");
            // It is round again as soon as it touches the line.
            let flatter = (now.stretch - before.stretch).abs();
            assert!(flatter < 0.12, "{time}: {flatter}");
            // Its places are counted from the upper side, so the same ones belong together.
            for (one, other) in now.line.iter().zip(&before.line).take(60) {
                assert!(one.distance(*other) < 0.03, "the line at {time}");
            }
            before = now;
        }
    }

    #[test]
    fn it_lands_where_the_window_begins_whenever_it_sets_off() {
        let run = Run::new();
        for time in times(2.4) {
            for mirrored in [false, true] {
                let plate = Plate { mirrored, ..PLATE };
                let to = Point::new(if mirrored { 1072.0 } else { 128.0 }, 746.0);
                let pose = run.at(time, 2.0, 3.0);
                let jump = Jump::new(&pose, &plate, to, 1.5, 4.8);
                let first = jump.at(0.0).ball.unwrap();
                assert!(first.middle.distance(plate.place(pose.ball)) < 0.5);
                let last = jump.at(JUMP);
                let ball = last.ball.unwrap();
                assert!(ball.middle.distance(to) < 0.01, "{time}: {:?}", ball.middle);
                assert!((ball.radius - 4.8).abs() < 0.01);
                assert_eq!(last.soaked, 1.0);
                assert!(
                    last.lines.iter().all(Vec::is_empty),
                    "it took the line along"
                );
                for step in 0..=30 {
                    let shapes = jump.at(JUMP * step as f32 / 30.0);
                    let all = shapes.lines.iter().flatten();
                    let all = all.map(|(point, half)| point.x + point.y + half);
                    assert!(all.chain([ball.middle.x]).all(f32::is_finite));
                }
            }
        }
    }

    #[test]
    fn the_plate_only_becomes_larger_until_it_is_the_window() {
        let window = Rectangle {
            x: 50.0,
            y: 40.0,
            width: 1100.0,
            height: 720.0,
        };
        let plate = PLATE.area();
        let (mut before, round) = open(plate, window, 0.0, 8.0);
        assert_eq!((before, round), (plate, plate.width * ROUND));
        for time in times(OPENS) {
            let (now, _) = open(plate, window, time, 8.0);
            assert!(now.width >= before.width && now.height >= before.height);
            // It becomes wide first.
            let wide = (now.width - plate.width) / (window.width - plate.width);
            let high = (now.height - plate.height) / (window.height - plate.height);
            assert!(wide >= high - 1e-3, "{time}");
            before = now;
        }
        let (last, round) = open(plate, window, OPENS, 8.0);
        assert!((last.width - 1100.0).abs() < 0.1 && (last.height - 720.0).abs() < 0.1);
        assert!((round - 8.0).abs() < 0.1);
    }

    #[test]
    fn without_movement_it_is_the_logo_as_well() {
        let still = still(&PLATE);
        let moving = Run::new().at(RESTS, 0.2, 1.2).shapes(&PLATE);
        let (still, moving) = (still.ball.unwrap(), moving.ball.unwrap());
        assert!(still.middle.distance(moving.middle) < 1.0);
        assert!((still.radius - moving.radius).abs() < 0.01);
    }
}
