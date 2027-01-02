//! LANlah: chat, voice and screen sharing with everyone on your network, without
//! a server.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod caller;
mod errands;
mod logging;
mod options;
mod releases;
#[cfg(feature = "remote")]
mod remote;
mod render;
mod replace;
mod splash;
mod swap;
mod transcript;
mod ui;
mod view;

use std::cell::RefCell;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use anyhow::Context;
use iced::{Pixels, Size, window};
use lanlah_desktop::{Autostart, Curfew};
use lanlah_engine::load_settings;
use lanlah_engine::settings::Language;
use lanlah_engine::{
    Bell, Booth, Engine, Event, Lock, Paths, Settings, StartError, Surroundings, VERSION,
};
use mimalloc::MiMalloc;
use tokio::sync::mpsc;

use app::looks::{self, Worn};
use app::{App, Start};
use errands::Errand;
use options::{HELP, Options, Request};
use ui::i18n::{Lang, Phrase};
use ui::{fonts, theme};

#[global_allocator]
static GLOBAL: MiMalloc = MiMalloc;

/// How long a restarted client waits for the previous one to finish, and a second one for the first
/// one to hear it.
const PATIENCE: Duration = Duration::from_secs(10);
/// After this time, somebody wonders whether anything happens at all.
const WONDER: Duration = Duration::from_millis(600);
/// The same for whoever is going to remove everything.
const MORE_PATIENCE: Duration = Duration::from_secs(30);
/// The smallest window everything still fits into.
const SMALLEST: Size = Size::new(420.0, 480.0);

/// Starts LANlah only to open a film for another one, see [`lanlah_engine::project`].
const PROJECTOR: &str = "--projector";

fn main() -> ExitCode {
    if std::env::args_os()
        .nth(1)
        .is_some_and(|word| word == PROJECTOR)
    {
        return lanlah_engine::project();
    }
    if let Some(code) = replace::take_over(std::env::args_os().skip(1)) {
        return code;
    }
    if let Some(code) = swap::take_over(std::env::args_os().skip(1)) {
        return code;
    }
    // Whatever takes time later is measured from here.
    logging::uptime();
    let options = match Request::parse(std::env::args_os().skip(1)) {
        Ok(Request::Run(options)) => options,
        Ok(Request::Unregister) => {
            return match lanlah_desktop::unregister() {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => answer(&error.to_string(), ExitCode::FAILURE),
            };
        }
        Ok(Request::RemoveData(options)) => return remove_data(&options),
        Ok(Request::Errand(errand, options)) => return go(&errand, &options),
        Ok(Request::Version) => return answer(&format!("lanlah {VERSION}"), ExitCode::SUCCESS),
        Ok(Request::Help) => return answer(HELP, ExitCode::SUCCESS),
        Err(error) => return answer(&format!("{error}\n\n{HELP}"), ExitCode::from(2)),
    };
    let paths = options.paths();
    let result = match paths.clone() {
        Some(paths) => run(options, paths),
        None => Err(StartError::NoHome.into()),
    };
    let Err(error) = result else {
        return ExitCode::SUCCESS;
    };
    tracing::error!("could not start: {error:#}");
    complain(&error, paths.as_ref());
    ExitCode::FAILURE
}

/// Where films are opened. They come from others, so that happens in a process of its own.
fn booth() -> Booth {
    match std::env::current_exe() {
        Ok(program) => Booth::Process {
            program,
            words: vec![PROJECTOR.into()],
        },
        Err(error) => {
            tracing::warn!(%error, "nobody knows where LANlah is");
            Booth::Here
        }
    }
}

/// Does something without a window, and says how that went.
#[expect(clippy::print_stdout, reason = "this is what was asked for")]
fn go(errand: &Errand, options: &Options) -> ExitCode {
    let paths = options.paths().ok_or(StartError::NoHome);
    attach();
    let mut say = |text: &str| println!("{text}");
    let result = paths
        .map_err(Into::into)
        .and_then(|paths| errands::run(errand, &paths, &mut say));
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => answer(&reasons(&error), ExitCode::FAILURE),
    }
}

/// Removes everything that LANlah has kept, and says how that went.
fn remove_data(options: &Options) -> ExitCode {
    let paths = options.paths();
    // Nobody knows the language of the user any more after that.
    let lang = language(paths.as_ref());
    let result = match &paths {
        Some(paths) => leave(options, paths),
        None => Err(StartError::NoHome.into()),
    };
    // Whoever has pressed a button does not read what a program prints.
    match result {
        Ok(()) if options.follows => {
            tell(rfd::MessageLevel::Info, Phrase::AllRemoved.get(lang));
            ExitCode::SUCCESS
        }
        Err(error) if options.follows => {
            let title = Phrase::NotAllRemoved.get(lang);
            tell(rfd::MessageLevel::Error, &format!("{title}\n\n{error:#}"));
            ExitCode::FAILURE
        }
        Ok(()) => answer(
            "Everything that LANlah has kept is removed.",
            ExitCode::SUCCESS,
        ),
        Err(error) => {
            let text = format!("Not everything could be removed: {error:#}");
            answer(&text, ExitCode::FAILURE)
        }
    }
}

fn leave(options: &Options, paths: &Paths) -> anyhow::Result<()> {
    if options.data.is_none() {
        lanlah_desktop::unregister()?;
        lanlah_desktop::forget_crashes()?;
    } else {
        // The system may know another copy, with other data.
        for is_hidden in [true, false] {
            Autostart::new(options.at_start(is_hidden))?.revoke()?;
        }
    }
    if !paths.data().exists() && !paths.settings().exists() {
        return Ok(());
    }
    let lock = match Lock::claim(paths) {
        Err(StartError::AlreadyRunning) => {
            if !options.follows {
                let asked = lanlah_desktop::ask_to_quit(paths.data());
                asked.context("LANlah is still running, and does not hear that it should quit")?;
            }
            claim(paths, MORE_PATIENCE)?
        }
        lock => lock?,
    };
    lanlah_engine::remove_everything(paths, lock).context("something is still in use")
}

fn run(options: Options, paths: Paths) -> anyhow::Result<()> {
    let patience = if options.follows {
        PATIENCE
    } else {
        Duration::ZERO
    };
    let lock = match claim(&paths, patience) {
        // The user was faster than the system.
        Err(StartError::AlreadyRunning) if options.is_hidden => return Ok(()),
        // Whoever starts it once more wants to see its window, or has opened a file.
        Err(StartError::AlreadyRunning) => match summon(&options, &paths)? {
            Some(lock) => lock,
            None => return Ok(()),
        },
        lock => lock?,
    };
    logging::start(&paths.logs())?;
    tracing::info!(VERSION, os = std::env::consts::OS, "starting");
    // Nobody should have to wonder whether anything happens.
    if !options.is_hidden {
        greet(&paths, &load_settings(&paths));
    }
    // An installer may need the files while everything here is still being opened.
    lanlah_desktop::come_back(&options.at_start(options.is_hidden));
    let (ask, farewells) = mpsc::unbounded_channel();
    // Nobody listens any more while quitting.
    let curfew = Curfew::new(move || {
        let _ = ask.send(());
    });
    let curfew = curfew
        .inspect_err(|error| tracing::warn!(%error, "nobody says when it is time to go"))
        .ok();
    if lanlah_engine::move_in(&paths).context("what was brought here cannot be moved")? {
        tracing::info!("somebody goes on here who comes from another computer");
    }

    let settings = load_settings(&paths);
    // Whoever has never been here has to see something.
    let is_hidden = options.is_hidden && !settings.profile.name.is_empty();
    if options.is_hidden && !is_hidden {
        greet(&paths, &settings);
    }
    render::wish(settings.graphics.clone(), !is_hidden);
    let surroundings = Surroundings {
        #[cfg(feature = "remote")]
        hardware: remote::hardware(),
        #[cfg(not(feature = "remote"))]
        hardware: lanlah_engine::Hardware::Real,
        bell: Bell::new(render::next_picture),
        booth: booth(),
        ..Surroundings::default()
    };
    let (engine, mut events) = Engine::start_in(paths.clone(), settings.clone(), surroundings)?;
    let Some(Event::Ready(ready)) = events.blocking_recv() else {
        anyhow::bail!("the engine stopped right away");
    };
    tracing::info!(after = ?logging::uptime(), "the engine runs");

    fonts::install();
    let worn = Worn::at_start(&paths, &settings);
    let system = iced::Settings {
        id: Some("lanlah".to_owned()),
        default_font: theme::SANS,
        default_text_size: Pixels(theme::size::BODY),
        // Everything that is not a rectangle smooths its own edges.
        antialiasing: false,
        vsync: settings.graphics.vsync,
        ..iced::Settings::default()
    };
    #[cfg(feature = "remote")]
    remote::start();
    let start = RefCell::new(Some(Start {
        options,
        is_hidden,
        paths,
        lock,
        settings,
        worn,
        engine,
        events,
        ready: *ready,
        curfew,
        farewells,
    }));
    iced::daemon(
        move || App::boot(start.take().expect("the application starts once")),
        App::update,
        view::root,
    )
    .settings(system)
    .title(App::title)
    .theme(|app: &App, _window| app.theme())
    .style(|app, _theme| app.ground())
    .scale_factor(|app, _window| app.scale())
    .subscription(App::subscription)
    .run()
    .context("the window could not be opened")
}

/// Shows the logo until there is a window.
fn greet(paths: &Paths, settings: &Settings) {
    app::greet(
        paths,
        settings,
        &Worn::at_first(paths, settings),
        Duration::ZERO,
    );
}

/// Tells the one that is running why somebody has started another one.
fn pass_on(options: &Options, paths: &Paths) -> std::io::Result<()> {
    if let Some(file) = &options.file {
        lanlah_desktop::hand_over(paths.data(), file)?;
    }
    lanlah_desktop::knock(paths.data())
}

/// Lets the one that is running show its window. That one may still be starting, and then it does
/// not hear anybody yet. Or it was just about to quit, and this one goes on in its place.
fn summon(options: &Options, paths: &Paths) -> Result<Option<Lock>, StartError> {
    let start = Instant::now();
    let mut is_greeted = false;
    loop {
        if pass_on(options, paths).is_ok() {
            splash::end();
            return Ok(None);
        }
        match Lock::claim(paths) {
            Err(StartError::AlreadyRunning) if start.elapsed() < PATIENCE => {}
            result => return result.map(Some),
        }
        if !is_greeted && start.elapsed() > WONDER {
            is_greeted = true;
            greet(paths, &load_settings(paths));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Claims the data folder. After a restart, the previous client may still be
/// saying goodbye.
fn claim(paths: &Paths, patience: Duration) -> Result<Lock, StartError> {
    let start = Instant::now();
    loop {
        match Lock::claim(paths) {
            Err(StartError::AlreadyRunning) if start.elapsed() < patience => {
                std::thread::sleep(Duration::from_millis(100));
            }
            result => return result,
        }
    }
}

/// What all windows have in common. This is the main one.
fn window() -> window::Settings {
    let pixels = include_bytes!("../../../assets/icon/window-64.rgba");
    window::Settings {
        size: app::SIZE,
        min_size: Some(SMALLEST),
        exit_on_close_request: false,
        // Tests stay out of the way of whoever is using the computer.
        #[cfg(all(feature = "remote", windows))]
        position: window::Position::Specific(iced::Point::new(-5000.0, 0.0)),
        icon: window::icon::from_rgba(pixels.to_vec(), 64, 64).ok(),
        #[cfg(target_os = "linux")]
        platform_specific: window::settings::PlatformSpecific {
            // Connects the window to its desktop entry and thereby to its icon.
            application_id: "lanlah".to_owned(),
            ..Default::default()
        },
        ..window::Settings::default()
    }
}

/// Prints something for whoever started the application from a terminal.
#[expect(clippy::print_stdout, reason = "this is what was asked for")]
fn answer(text: &str, code: ExitCode) -> ExitCode {
    attach();
    println!("{text}");
    code
}

/// Makes sure that whoever has started this program from a terminal sees what it prints.
fn attach() {
    #[cfg(windows)]
    // SAFETY: Has no preconditions. It fails without consequences when there is
    // no terminal, or when the output already goes somewhere.
    unsafe {
        use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
        AttachConsole(ATTACH_PARENT_PROCESS)
    };
}

/// Why something did not work, without saying the same twice.
fn reasons(error: &anyhow::Error) -> String {
    let mut reasons: Vec<String> = Vec::new();
    for reason in error.chain().map(ToString::to_string) {
        if reasons.last().is_none_or(|last| !last.ends_with(&reason)) {
            reasons.push(reason);
        }
    }
    reasons.join(": ")
}

/// The language that the user has chosen.
fn language(paths: Option<&Paths>) -> Lang {
    paths.map_or_else(
        || Lang::resolve(Language::System),
        |paths| looks::spoken(paths, &load_settings(paths)),
    )
}

/// Tells the user why there is no window.
fn complain(error: &anyhow::Error, paths: Option<&Paths>) {
    let lang = language(paths);
    if matches!(error.downcast_ref(), Some(StartError::AlreadyRunning)) {
        return tell(rfd::MessageLevel::Info, Phrase::AlreadyRunning.get(lang));
    }
    let title = Phrase::CannotStart.get(lang);
    tell(rfd::MessageLevel::Error, &format!("{title}\n\n{error:#}"));
}

/// Says something without a window.
fn tell(level: rfd::MessageLevel, text: &str) {
    splash::end();
    if cfg!(feature = "remote") {
        // Tests stay out of the way of whoever is using the computer.
        let _ = answer(text, ExitCode::SUCCESS);
        return;
    }
    let dialog = rfd::MessageDialog::new().set_level(level);
    dialog.set_title("LANlah").set_description(text).show();
}
