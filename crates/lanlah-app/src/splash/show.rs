//! Puts the logo on the screen and lets it open into the window.

use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use iced::window::raw_window_handle::HasWindowHandle;
use iced::{Color, Point, Rectangle, Size};
use lanlah_desktop::{Area, Float, Screen, Veil};

use super::paint::{Canvas, Cover};
use super::run::{self, JUMP, Jump, ONCE, OPENS, Plate, ROUND, Run, Shapes};
use super::{Flight, Look};
use crate::logging::uptime;

/// How large the plate is, and how far the dark around it reaches, on a usual screen.
const PLATE: f32 = 176.0;
const SHADOW: f32 = 34.0;
const DARK: f32 = 0.42;
/// How much of its edge can be seen.
const EDGE: f32 = 0.55;
/// How long it takes to appear, and to disappear where nothing goes on from it.
const APPEAR: f32 = 0.16;
const FADE: f32 = 0.16;
/// How thick the line of the window is to both sides, and how large the dot at its beginning.
const LINE: f32 = 1.5;
const DOT: f32 = 4.8;
/// How round windows are since Windows 11.
const CORNER: f32 = 8.0;
/// How many pictures the screen may need before it shows that the veil is gone.
const LATE: u8 = 3;
/// How long the ball stays where it has landed, until the window has drawn the dot.
const STAYS: f32 = 0.05;
/// How long a window may take to become as large as the screen, or to say where its line begins.
const SOON: Duration = Duration::from_millis(500);
/// How long a window without anything in it stays hidden, and how long there is a logo at most.
const EMPTY: Duration = Duration::from_secs(10);
const LONGEST: Duration = Duration::from_secs(90);

/// What the window has to tell the logo, and the other way round.
///
/// Nobody may do anything to a window while they hold this. Windows asks the thread of the window
/// about that, and if it waits here, both would wait forever.
struct News {
    /// Until the logo takes it.
    veil: Option<Veil>,
    /// Since when there is something in the window, and whether a line draws the rest of it.
    there: Option<(Instant, bool)>,
    /// Where that line begins, in the units of the window.
    aim: Option<Point>,
    /// When the ball is there.
    lands: Option<Instant>,
}

impl News {
    const NONE: Self = Self {
        veil: None,
        there: None,
        aim: None,
        lands: None,
    };
}

static NEWS: Mutex<News> = Mutex::new(News::NONE);
/// Whether there is a logo. The window asks for every picture, so that has to be quick.
static IS_ON: AtomicBool = AtomicBool::new(false);
/// Whether it still waits for something in the window.
static WAITS: AtomicBool = AtomicBool::new(false);
/// Whether it should go right now.
static IS_OVER: AtomicBool = AtomicBool::new(false);

fn news() -> MutexGuard<'static, News> {
    NEWS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whatever happens to the logo, everybody sees the window in the end.
struct Curtain;

impl Drop for Curtain {
    fn drop(&mut self) {
        let left = {
            let mut news = news();
            IS_ON.store(false, Ordering::Release);
            WAITS.store(false, Ordering::Release);
            std::mem::replace(&mut *news, News::NONE)
        };
        // If there is a veil in it, it is lifted here.
        drop(left);
    }
}

/// Shows the logo, unless it is there already.
pub(crate) fn begin(look: Look) {
    // That only says how the first window opens, and the logo of that one has no patience.
    if look.patience.is_zero() && lanlah_desktop::starts_small() {
        return;
    }
    if IS_ON.swap(true, Ordering::AcqRel) {
        return;
    }
    IS_OVER.store(false, Ordering::Release);
    WAITS.store(true, Ordering::Release);
    let curtain = Curtain;
    let play = move || {
        let _curtain = curtain;
        if let Err(error) = play(&look) {
            tracing::info!(%error, "there is no logo to look at");
        }
    };
    let thread = thread::Builder::new().name("splash".to_owned()).spawn(play);
    if let Err(error) = thread {
        tracing::info!(%error, "there is no logo to look at");
    }
}

/// Takes it away at once, because somebody has something to do or something to read.
pub(crate) fn end() {
    IS_OVER.store(true, Ordering::Release);
}

/// Hides the window until there is something in it.
pub(crate) fn veil(window: &impl HasWindowHandle) {
    if !IS_ON.load(Ordering::Acquire) {
        return;
    }
    let mut veil = Veil::over(window);
    let mut news = news();
    // It may have gone just now.
    if IS_ON.load(Ordering::Acquire) {
        std::mem::swap(&mut news.veil, &mut veil);
    }
    drop(news);
    // What nobody has taken is lifted again.
    drop(veil);
}

/// There is something in the window. Whether a line draws the rest decides how the logo goes.
pub(crate) fn is_there(has_entrance: bool) {
    if WAITS.swap(false, Ordering::AcqRel) {
        news().there = Some((Instant::now(), has_entrance));
    }
}

/// Lets the ball land where the line begins, and says when that is.
pub(crate) fn flight(to: Point) -> Flight {
    if !IS_ON.load(Ordering::Acquire) || IS_OVER.load(Ordering::Acquire) {
        return Flight::None;
    }
    let mut news = news();
    if let Some(lands) = news.lands {
        return Flight::Lands(lands.saturating_duration_since(Instant::now()));
    }
    news.aim = Some(to);
    Flight::Waits
}

/// How the logo leaves.
enum Exit {
    /// It opens into the window.
    Opens(Box<Opening>),
    /// It gets out of the way.
    Fades(Instant),
}

struct Opening {
    since: Instant,
    jump: Jump,
    /// What is painted, on the screens. Everything else is counted from its corner.
    all: Area,
    plate: Rectangle,
    window: Rectangle,
    round: f32,
    /// How many pictures there have been since the veil is gone.
    after: u8,
}

fn play(look: &Look) -> io::Result<()> {
    let begun = Instant::now();
    // A window that comes back is mostly there before anybody could look at a logo.
    while begun.elapsed() < look.patience {
        if news().there.is_some() || IS_OVER.load(Ordering::Acquire) {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(5));
    }
    let start = Instant::now();
    let screen = Screen::near(look.place.map(area)).ok_or(io::ErrorKind::NotFound)?;
    let mut float = Float::new()?;
    let mut cover = Cover::default();
    let plate = Plate {
        middle: middle(look, &screen),
        size: PLATE * screen.scale,
        mirrored: look.rtl,
    };
    let run = Run::new();
    let mut veil = None;
    let mut exit = None;
    let mut is_shown = false;
    while !IS_OVER.load(Ordering::Acquire) && begun.elapsed() < LONGEST {
        let time = start.elapsed().as_secs_f32();
        if exit.is_none() {
            exit = leave(look, &run, &plate, time, &mut veil);
            if let Some(Exit::Opens(_)) = exit {
                tracing::info!(after = ?uptime(), "the logo opens into the window");
            }
        }
        let goes_on = match &mut exit {
            None => {
                stand(
                    &mut float,
                    &mut cover,
                    look,
                    &run,
                    &plate,
                    (time, 0.0),
                    screen.scale,
                )?;
                true
            }
            Some(Exit::Fades(since)) => {
                let gone = since.elapsed().as_secs_f32() / FADE;
                let state = (time, gone.min(1.0));
                stand(
                    &mut float,
                    &mut cover,
                    look,
                    &run,
                    &plate,
                    state,
                    screen.scale,
                )?;
                gone < 1.0 && look.moves
            }
            Some(Exit::Opens(opening)) => {
                opening.show(&mut float, &mut cover, look, screen.scale, &mut veil)?;
                opening.since.elapsed().as_secs_f32() < JUMP + STAYS
            }
        };
        if !std::mem::replace(&mut is_shown, true) {
            tracing::info!(after = ?uptime(), "the logo is there");
        }
        if !goes_on {
            break;
        }
        float.rest();
    }
    Ok(())
}

/// Where the middle of the plate is: in the middle of the window, as far as that is on a screen.
fn middle(look: &Look, screen: &Screen) -> Point {
    let whole = rectangle(screen.area);
    let Some(place) = look.place.filter(|_| !look.is_maximized) else {
        return whole.center();
    };
    if cfg!(feature = "remote") {
        // The windows of tests are where nobody sees them.
        return place.center();
    }
    let middle = place.center();
    let room = PLATE * screen.scale;
    let within = |at: f32, from: f32, length: f32| {
        let half = (length / 2.0).min(room);
        at.clamp(from + half, from + length - half)
    };
    Point::new(
        within(middle.x, whole.x, whole.width),
        within(middle.y, whole.y, whole.height),
    )
}

/// Finds out whether the window is ready, and how the logo leaves then.
fn leave(
    look: &Look,
    run: &Run,
    plate: &Plate,
    time: f32,
    veil: &mut Option<Veil>,
) -> Option<Exit> {
    let (there, aim) = {
        let mut news = news();
        if veil.is_none() {
            *veil = news.veil.take();
        }
        (news.there, news.aim)
    };
    let fades = |veil: &mut Option<Veil>| {
        // It lies behind the logo, which only has to get out of the way.
        *veil = None;
        Some(Exit::Fades(Instant::now()))
    };
    let Some((there, has_entrance)) = there else {
        // Whoever has to wait for so long at least sees that there is a window.
        let is_late = time > EMPTY.as_secs_f32() && veil.is_some();
        return is_late.then(|| fades(veil)).flatten();
    };
    let is_patient = there.elapsed() < SOON;
    let Some(over) = veil else {
        return fades(veil);
    };
    if look.is_maximized && !over.is_maximized() && is_patient {
        return None;
    }
    if !has_entrance || !look.moves {
        return fades(veil);
    }
    let (frame, inside) = (over.frame(), over.inside());
    let round = if over.is_round() { CORNER } else { 0.0 };
    let Some(aim) = aim else {
        return if is_patient { None } else { fades(veil) };
    };
    // A fast computer is ready while the ball still falls. But it is there to be looked at, so it
    // plays once. A window that only comes back does not have to wait for that.
    if look.patience.is_zero() && time < ONCE {
        return None;
    }
    let (window, (inside, scale)) = frame.zip(inside)?;
    let window = rectangle(window);
    let own = plate.area();
    let reach = SHADOW * plate.size / PLATE * 1.3;
    let all = area(own.expand(reach).union(&window));
    let corner = Point::new(all.x as f32, all.y as f32) - Point::ORIGIN;
    let scale = scale * look.scale;
    let to = Point::new(
        inside.x as f32 + aim.x * scale,
        inside.y as f32 + aim.y * scale,
    ) - corner;
    // The line goes through the whole window, and the plate was only a small part of that.
    let above = (own.y - window.y) / own.height;
    let until = if plate.mirrored {
        (own.x + own.width - window.x) / own.width
    } else {
        (window.x + window.width - own.x) / own.width
    };
    let pose = run.at(time, above.max(0.0) + 0.2, until.max(1.0) + 0.2);
    let moved = Plate {
        middle: plate.middle - corner,
        ..*plate
    };
    let since = Instant::now();
    news().lands = Some(since + Duration::from_secs_f32(JUMP));
    Some(Exit::Opens(Box::new(Opening {
        since,
        jump: Jump::new(&pose, &moved, to, LINE * scale, DOT * scale),
        all,
        plate: moved.area(),
        window: window - corner,
        round: round * scale,
        after: 0,
    })))
}

/// Shows the logo while it waits, or while it gets out of the way: `gone` says how far that is.
fn stand(
    float: &mut Float,
    cover: &mut Cover,
    look: &Look,
    run: &Run,
    plate: &Plate,
    (time, gone): (f32, f32),
    scale: f32,
) -> io::Result<()> {
    let reach = SHADOW * scale;
    let all = area(plate.area().expand(reach * 1.3));
    let corner = Point::new(all.x as f32, all.y as f32) - Point::ORIGIN;
    let mut plate = Plate {
        middle: plate.middle - corner,
        ..*plate
    };
    let mut opacity = 1.0 - run::smooth(gone);
    let shapes = if look.moves {
        // It is there with the first picture, and only has to become a little larger.
        let come = run::smooth(time / APPEAR + 0.25);
        plate.size *= (0.9 + 0.1 * come) * (1.0 - 0.08 * run::smooth(gone));
        opacity *= (time / 0.09 + 0.4).min(1.0);
        run.at(time, 0.1, 1.1).shapes(&plate)
    } else {
        run::still(&plate)
    };
    float.show(all, opacity, |dots, width| {
        let mut canvas = Canvas::new(dots, width, cover);
        let own = plate.area();
        canvas.sheet(own, plate.size * ROUND, look.sheet);
        paint(&mut canvas, look, &shapes, true);
        canvas.edge(own, plate.size * ROUND, scale, look.faint.scale_alpha(EDGE));
        canvas.shadow(own, plate.size * ROUND, reach, DARK);
    })
}

impl Opening {
    fn show(
        &mut self,
        float: &mut Float,
        cover: &mut Cover,
        look: &Look,
        scale: f32,
        veil: &mut Option<Veil>,
    ) -> io::Result<()> {
        let time = self.since.elapsed().as_secs_f32();
        if time >= OPENS {
            *veil = None;
            self.after = self.after.saturating_add(1);
        }
        let shapes = self.jump.at(time);
        // The sheet is as large as the window now, and has the same color. So nobody sees when
        // it goes.
        let has_sheet = self.after <= LATE;
        float.show(self.all, 1.0, |dots, width| {
            let mut canvas = Canvas::new(dots, width, cover);
            if !has_sheet {
                paint(&mut canvas, look, &shapes, false);
                return;
            }
            let (own, round) = run::open(self.plate, self.window, time, self.round);
            canvas.sheet(own, round, look.sheet);
            paint(&mut canvas, look, &shapes, true);
            let left = 1.0 - run::smooth(time / 0.12);
            if left > 0.0 {
                canvas.edge(own, round, scale, look.faint.scale_alpha(EDGE * left));
                canvas.shadow(own, round, SHADOW * scale, DARK * left);
            }
        })
    }
}

/// Paints the line and the ball. If they are `inside`, they cannot be seen next to the sheet.
fn paint(canvas: &mut Canvas<'_>, look: &Look, shapes: &Shapes, inside: bool) {
    for line in &shapes.lines {
        canvas.line(line, look.line, inside);
    }
    if let Some(ball) = shapes.ball {
        let mix = |from: f32, to: f32| (to - from).mul_add(shapes.soaked, from);
        let color = Color::from_rgb(
            mix(look.ink.r, look.line.r),
            mix(look.ink.g, look.line.g),
            mix(look.ink.b, look.line.b),
        );
        canvas.ball(ball, color, inside);
    }
}

fn rectangle(area: Area) -> Rectangle {
    Rectangle::new(
        Point::new(area.x as f32, area.y as f32),
        Size::new(area.width as f32, area.height as f32),
    )
}

/// Whole dots around something.
fn area(place: Rectangle) -> Area {
    let (x, y) = (place.x.floor(), place.y.floor());
    Area {
        x: x as i32,
        y: y as i32,
        width: (place.x + place.width - x).ceil() as i32,
        height: (place.y + place.height - y).ceil() as i32,
    }
}
