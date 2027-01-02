//! Landlock decides about files, and a filter for calls to the system about everything else.

use std::fs::{self, OpenOptions};
use std::io;
use std::mem::offset_of;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::ptr;

use libc::{c_long, sock_filter};

use super::Walls;

pub(super) fn build() -> Walls {
    // Nothing that this process does may give it more rights than it has. Both walls insist on it.
    // SAFETY: A plain call.
    let is_modest = unsafe { libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) } == 0;
    let files = is_modest && keep_from_files().is_ok();
    let calls = is_modest && keep_from_calls().is_ok();
    Walls {
        files,
        network: calls,
        programs: calls,
    }
}

fn check(result: c_long) -> io::Result<c_long> {
    if result < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(result)
}

// --- Files ------------------------------------------------------------------------------------

/// Where drivers of graphics cards are, and what they want to know about the computer.
const READABLE: [&str; 15] = [
    "/usr",
    "/lib",
    "/lib32",
    "/lib64",
    "/etc",
    "/opt",
    "/proc",
    "/sys",
    // Systems that keep programs somewhere else.
    "/app",
    "/gnu/store",
    "/nix/store",
    "/run/current-system",
    "/run/host",
    "/run/opengl-driver",
    "/snap",
];
/// The graphics cards themselves, and what everybody needs.
const DEVICES: [&str; 8] = [
    "/dev/dma_heap",
    "/dev/dri",
    "/dev/kfd",
    "/dev/null",
    "/dev/random",
    "/dev/udmabuf",
    "/dev/urandom",
    "/dev/zero",
];

/// What somebody can do with files, as Landlock counts it.
const WRITE_FILE: u64 = 1 << 1;
const READ_FILE: u64 = 1 << 2;
const READ_FOLDER: u64 = 1 << 3;
const COMMAND_DEVICE: u64 = 1 << 15;

/// Which ways it should look after. The kernel copies it, and ignores zeros that it does not know.
#[repr(C)]
#[derive(Default)]
struct Ways {
    files: u64,
    network: u64,
    others: u64,
}

/// What is allowed in a folder, and in everything that is in it.
#[repr(C, packed)]
struct Rule {
    allowed: u64,
    folder: i32,
}

fn keep_from_files() -> io::Result<()> {
    const VERSION: u32 = 1;
    const FOLDER: u32 = 1;

    // SAFETY: Without a structure, this only asks for the version.
    let version = check(unsafe {
        libc::syscall(
            libc::SYS_landlock_create_ruleset,
            ptr::null::<Ways>(),
            0,
            VERSION,
        )
    })?;
    let known = match version {
        ..=1 => 13,
        2 => 14,
        3 | 4 => 15,
        _ => 16,
    };
    let ways = Ways {
        files: (1 << known) - 1,
        ..Ways::default()
    };
    // SAFETY: The structure is as large as it says. What comes back belongs to nobody else.
    let rules = unsafe {
        let (place, size) = (&raw const ways, size_of::<Ways>());
        let rules = check(libc::syscall(
            libc::SYS_landlock_create_ruleset,
            place,
            size,
            0,
        ))?;
        OwnedFd::from_raw_fd(rules as i32)
    };
    let allow = |path: &Path, allowed: u64| -> io::Result<()> {
        let mut options = OpenOptions::new();
        // Whatever is not there needs no rule.
        let Ok(folder) = options.read(true).custom_flags(libc::O_PATH).open(path) else {
            return Ok(());
        };
        let is_folder = folder.metadata().is_ok_and(|about| about.is_dir());
        let rule = Rule {
            allowed: allowed & ways.files & if is_folder { !0 } else { !READ_FOLDER },
            folder: folder.as_raw_fd(),
        };
        // SAFETY: Both are open, and the kernel copies the rule.
        check(unsafe {
            let place = &raw const rule;
            libc::syscall(
                libc::SYS_landlock_add_rule,
                rules.as_raw_fd(),
                FOLDER,
                place,
                0,
            )
        })
        .map(drop)
    };
    for path in READABLE {
        allow(Path::new(path), READ_FILE | READ_FOLDER)?;
    }
    for path in DEVICES.iter().map(PathBuf::from).chain(cards()) {
        allow(&path, READ_FILE | WRITE_FILE | READ_FOLDER | COMMAND_DEVICE)?;
    }
    // SAFETY: A plain call.
    check(unsafe { libc::syscall(libc::SYS_landlock_restrict_self, rules.as_raw_fd(), 0) })
        .map(drop)
}

/// The graphics cards of NVIDIA have names of their own.
fn cards() -> impl Iterator<Item = PathBuf> {
    let devices = fs::read_dir("/dev").into_iter().flatten().flatten();
    devices
        .filter(|device| device.file_name().as_encoded_bytes().starts_with(b"nvidia"))
        .map(|device| device.path())
}

// --- Calls ------------------------------------------------------------------------------------

/// What no decoder and no driver needs: the network, other programs, and everything that has often
/// been a way out.
const FORBIDDEN: [c_long; 44] = [
    libc::SYS_socket,
    libc::SYS_socketpair,
    libc::SYS_connect,
    libc::SYS_bind,
    libc::SYS_listen,
    libc::SYS_accept,
    libc::SYS_accept4,
    // This one can do all of the above by itself.
    libc::SYS_io_uring_setup,
    libc::SYS_io_uring_enter,
    libc::SYS_io_uring_register,
    libc::SYS_execve,
    libc::SYS_execveat,
    libc::SYS_kill,
    libc::SYS_tkill,
    libc::SYS_rt_sigqueueinfo,
    libc::SYS_rt_tgsigqueueinfo,
    libc::SYS_pidfd_open,
    libc::SYS_pidfd_getfd,
    libc::SYS_pidfd_send_signal,
    libc::SYS_ptrace,
    libc::SYS_process_vm_readv,
    libc::SYS_process_vm_writev,
    libc::SYS_mount,
    libc::SYS_umount2,
    libc::SYS_pivot_root,
    libc::SYS_chroot,
    libc::SYS_move_mount,
    libc::SYS_open_tree,
    libc::SYS_fsopen,
    libc::SYS_unshare,
    libc::SYS_setns,
    libc::SYS_name_to_handle_at,
    libc::SYS_open_by_handle_at,
    libc::SYS_bpf,
    libc::SYS_perf_event_open,
    libc::SYS_userfaultfd,
    libc::SYS_keyctl,
    libc::SYS_add_key,
    libc::SYS_request_key,
    libc::SYS_init_module,
    libc::SYS_finit_module,
    libc::SYS_delete_module,
    libc::SYS_kexec_load,
    libc::SYS_reboot,
];

/// For which processor a call was made. On this one, others mean something else by the same number.
const PROCESSOR: u32 = if cfg!(target_arch = "aarch64") {
    0xc000_00b7
} else {
    0xc000_003e
};
/// From here on, the same calls have a second number on x86-64.
const SECOND_NUMBERS: u32 = 0x4000_0000;

const fn step(code: u32, value: u32, if_so: usize, if_not: usize) -> sock_filter {
    sock_filter {
        code: code as u16,
        jt: if_so as u8,
        jf: if_not as u8,
        k: value,
    }
}

/// The program that the kernel runs before every call. Every step says how many of the next ones
/// are left out.
fn filter() -> Vec<sock_filter> {
    let load = |place: usize| {
        step(
            libc::BPF_LD | libc::BPF_W | libc::BPF_ABS,
            place as u32,
            0,
            0,
        )
    };
    let answer = |answer| step(libc::BPF_RET | libc::BPF_K, answer, 0, 0);
    let count = FORBIDDEN.len();
    let mut steps = vec![
        load(offset_of!(libc::seccomp_data, arch)),
        step(libc::BPF_JMP | libc::BPF_JEQ, PROCESSOR, 0, count + 3),
        load(offset_of!(libc::seccomp_data, nr)),
        step(libc::BPF_JMP | libc::BPF_JGE, SECOND_NUMBERS, count + 1, 0),
    ];
    steps.extend(FORBIDDEN.iter().enumerate().map(|(place, call)| {
        let to_the_end = count - place;
        step(libc::BPF_JMP | libc::BPF_JEQ, *call as u32, to_the_end, 0)
    }));
    steps.push(answer(libc::SECCOMP_RET_ALLOW));
    steps.push(answer(libc::SECCOMP_RET_ERRNO | libc::EPERM as u32));
    steps
}

fn keep_from_calls() -> io::Result<()> {
    let mut steps = filter();
    let program = libc::sock_fprog {
        len: steps.len() as u16,
        filter: steps.as_mut_ptr(),
    };
    // SAFETY: The kernel copies the program, which has as many steps as it says.
    check(unsafe {
        let (mode, place) = (libc::SECCOMP_SET_MODE_FILTER, &raw const program);
        libc::syscall(libc::SYS_seccomp, mode, 0, place)
    })
    .map(drop)
}
