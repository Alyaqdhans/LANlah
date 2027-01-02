//! Compiles the parts of FFmpeg that LANlah needs, and the few functions through which it talks to
//! them. `vendor/ffmpeg/README.md` says where they come from and which ones they are.

use std::env;
use std::ffi::OsStr;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

/// What something that asks for it is called in `libav*`, to tell its own functions from others.
const LIBRARIES: [&str; 5] = [
    "libavutil",
    "libavcodec",
    "libavformat",
    "libswresample",
    "libswscale",
];

fn main() {
    let here = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("Cargo says that"));
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo says that"));
    let target = env::var("TARGET").expect("Cargo says that");
    let ffmpeg = here.join("../../vendor/ffmpeg");
    let config = ffmpeg.join("config").join(&target);
    assert!(
        config.is_dir(),
        "FFmpeg has never been looked at for {target}. vendor/ffmpeg/README.md says how that works"
    );
    for path in ["build.rs", "native", "../../vendor/ffmpeg"] {
        println!("cargo::rerun-if-changed={path}");
    }

    let source = ffmpeg.join("src");
    let list = fs::read_to_string(config.join("sources.txt")).expect("the list is there");
    let (assembly, rest): (Vec<_>, Vec<_>) = list.lines().partition(|name| is(name, "asm"));

    // This takes minutes, and hardly ever changes. So it does not happen again just because
    // something in `native/` has.
    let tool = compiler(&source, &config).get_compiler();
    let mut state = format!("{} {:?}\n", tool.path().display(), tool.args());
    for folder in [&source, &config, &ffmpeg.join("vulkan")] {
        describe(folder, &mut state);
    }
    let stamp = out.join("ffmpeg.txt");
    if fs::read_to_string(&stamp).is_ok_and(|before| before == state) {
        println!("cargo::rustc-link-search=native={}", out.display());
    } else {
        // One library after the other, because each of them has to know which one it is.
        for library in LIBRARIES {
            let files = rest.iter().filter(|name| name.starts_with(library));
            let mut build = compiler(&source, &config);
            build.define("HAVE_AV_CONFIG_H", None);
            build.files(files.map(|name| source.join(name)));
            build.compile(&format!("lanlah_{library}"));
        }
        if !assembly.is_empty() {
            let objects = assemble(&assembly, &source, &config, &out, &target);
            cc::Build::new()
                .objects(objects)
                .compile("lanlah_ffmpeg_asm");
        }
        fs::write(&stamp, state).expect("there is room for a note");
    }

    let mut build = compiler(&source, &config);
    build.files([
        "native/film.c",
        "native/cut.c",
        "native/card.c",
        "native/glare.c",
    ]);
    build.compile("lanlah_film");
    // Whatever uses something comes before it.
    for library in LIBRARIES.iter().rev() {
        println!("cargo::rustc-link-lib=static=lanlah_{library}");
    }
    if !assembly.is_empty() {
        println!("cargo::rustc-link-lib=static=lanlah_ffmpeg_asm");
    }
    for library in system_libraries() {
        println!("cargo::rustc-link-lib={library}");
    }
    if target.contains("apple") {
        link_builtins();
    }
}

/// On macOS, FFmpeg asks how new the system is, and the compiler turns that into a call to a library
/// of its own. Rust has such a function as well, but when everything is optimised as a whole, it is
/// gone by the time the linker looks for it.
fn link_builtins() {
    let answer = Command::new("clang").arg("--print-resource-dir").output();
    let answer = answer.expect("the compiler is there");
    let folder = String::from_utf8(answer.stdout).expect("a path is a text");
    println!(
        "cargo::rustc-link-search=native={}/lib/darwin",
        folder.trim()
    );
    println!("cargo::rustc-link-lib=clang_rt.osx");
}

/// Writes down what is in a folder, and since when.
fn describe(folder: &Path, state: &mut String) {
    let entries = fs::read_dir(folder).expect("the folder is there");
    let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            describe(&path, state);
        } else if let Ok(about) = path.metadata() {
            let since = about.modified().ok();
            let line = writeln!(state, "{} {} {since:?}", path.display(), about.len());
            line.expect("there is always room in memory");
        }
    }
}

fn is(name: &str, ending: &str) -> bool {
    Path::new(name).extension() == Some(OsStr::new(ending))
}

/// What FFmpeg needs of the system.
fn system_libraries() -> &'static [&'static str] {
    match env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("windows") => &["bcrypt", "ole32", "user32"],
        Ok("macos") => &[
            "framework=CoreFoundation",
            "framework=CoreMedia",
            "framework=CoreServices",
            "framework=CoreVideo",
            "framework=VideoToolbox",
        ],
        _ => &["m", "dl", "pthread"],
    }
}

/// Everything in C is compiled like this.
fn compiler(source: &Path, config: &Path) -> cc::Build {
    let mut build = cc::Build::new();
    build
        .include(config)
        .include(source)
        .include(source.join("../vulkan"))
        .std("c17")
        // Debug builds would be far too slow to watch anything.
        .opt_level(2)
        .debug(false)
        .warnings(false)
        .define("_ISOC11_SOURCE", None)
        .define("_FILE_OFFSET_BITS", "64")
        .define("_LARGEFILE_SOURCE", None);
    if build.get_compiler().is_like_msvc() {
        build
            .include(source.join("compat/atomics/win32"))
            .include(source.join("compat/atomics"))
            .define("WIN32_LEAN_AND_MEAN", None)
            .define("_USE_MATH_DEFINES", None)
            .define("_CRT_SECURE_NO_WARNINGS", None)
            .define("_CRT_NONSTDC_NO_WARNINGS", None)
            .flag("-utf-8")
            .flag("-w");
    } else {
        // On macOS, asking for an old standard would hide half of the system.
        if env::var("CARGO_CFG_TARGET_OS").is_ok_and(|system| system != "macos") {
            build
                .define("_POSIX_C_SOURCE", "200112")
                .define("_XOPEN_SOURCE", "600");
        }
        build
            .define("PIC", None)
            .flag("-w")
            // Not every compiler refuses what would go wrong later.
            .flag("-Werror=implicit-function-declaration")
            .flag("-fno-math-errno")
            .flag("-fno-signed-zeros")
            .flag("-fomit-frame-pointer")
            .pic(true);
    }
    build
}

/// Turns the assembly for x86 into objects with `nasm`, which encodes and decodes AV1 already.
fn assemble(
    files: &[&str],
    source: &Path,
    config: &Path,
    out: &Path,
    target: &str,
) -> Vec<PathBuf> {
    let format: &[&str] = if target.contains("windows") {
        &["-fwin64"]
    } else if target.contains("apple") {
        &["-fmacho64", "-DPREFIX", "-DPIC"]
    } else {
        &["-felf64", "-DPIC"]
    };
    let folder = out.join("asm");
    fs::create_dir_all(&folder).expect("there is room for objects");
    let objects: Vec<PathBuf> = files
        .iter()
        .map(|name| folder.join(name.replace('/', "-")).with_extension("o"))
        .collect();
    let next = AtomicUsize::new(0);
    let workers = env::var("NUM_JOBS")
        .ok()
        .and_then(|count| count.parse().ok());
    thread::scope(|scope| {
        for _ in 0..workers.unwrap_or(4) {
            scope.spawn(|| {
                while let Some(number) = next_of(&next, files.len()) {
                    let file = source.join(files[number]);
                    let status = Command::new("nasm")
                        .args(format)
                        .arg(folder_flag(config))
                        .arg(folder_flag(source))
                        .arg(folder_flag(file.parent().expect("it is in a folder")))
                        .arg("-Pconfig.asm")
                        .arg("-o")
                        .arg(&objects[number])
                        .arg(&file)
                        .status();
                    let status = status.expect("nasm is needed, see CONTRIBUTING.md");
                    assert!(status.success(), "nasm could not read {}", files[number]);
                }
            });
        }
    });
    objects
}

fn next_of(next: &AtomicUsize, count: usize) -> Option<usize> {
    let number = next.fetch_add(1, Ordering::Relaxed);
    (number < count).then_some(number)
}

/// Where `nasm` looks for other files. It wants a separator at the end.
fn folder_flag(folder: &Path) -> String {
    format!("-I{}/", folder.display())
}
