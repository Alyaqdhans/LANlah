//! A container like those of apps from the store. One that has asked for nothing only reaches what
//! belongs to Windows itself.

use std::env;
use std::ffi::{OsStr, OsString, c_void};
use std::io::{self, PipeReader, PipeWriter};
use std::marker::PhantomData;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle};
use std::path::Path;
use std::ptr;
use std::sync::{Mutex, PoisonError};

use windows_sys::Win32::Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation};
use windows_sys::Win32::Security::Isolation::{
    CreateAppContainerProfile, DeleteAppContainerProfile,
};
use windows_sys::Win32::Security::{
    FreeSid, GetTokenInformation, PSID, SECURITY_CAPABILITIES, TOKEN_QUERY, TokenIsAppContainer,
};
use windows_sys::Win32::System::JobObjects::{
    CreateJobObjectW, JOB_OBJECT_LIMIT_ACTIVE_PROCESS, JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_UILIMIT_READCLIPBOARD,
    JOB_OBJECT_UILIMIT_WRITECLIPBOARD, JOBOBJECT_BASIC_UI_RESTRICTIONS,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOBOBJECTINFOCLASS, JobObjectBasicUIRestrictions,
    JobObjectExtendedLimitInformation, SetInformationJobObject,
};
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows_sys::Win32::System::Threading::{
    BELOW_NORMAL_PRIORITY_CLASS, CREATE_UNICODE_ENVIRONMENT, CreateProcessW, DETACHED_PROCESS,
    DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, GetCurrentProcess, INFINITE,
    InitializeProcThreadAttributeList, OpenProcessToken,
    PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
    PROC_THREAD_ATTRIBUTE_JOB_LIST, PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY,
    PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES, PROCESS_INFORMATION, STARTF_USESTDHANDLES,
    STARTUPINFOEXW, TerminateProcess, UpdateProcThreadAttribute, WaitForSingleObject,
};
use windows_sys::core::BOOL;

use super::Walls;

/// `PROCESS_CREATION_CHILD_PROCESS_RESTRICTED`: it cannot start other programs.
const ALONE: u32 = 1;
/// No code of others: no extensions that other programs put everywhere, and nothing out of the
/// network or out of files that somebody with as few rights has written. Drivers of graphics cards
/// make code while they run, so that has to stay possible.
const MITIGATIONS: u64 = 1 << 32 | 1 << 52 | 1 << 56;

fn check(is_done: BOOL) -> io::Result<()> {
    if is_done == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// As the system wants texts.
fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain([0]).collect()
}

/// An entry in the list of containers, with a folder of its own. The system looks for both when
/// somebody moves in, and never again. So they are gone after that, and nothing of them stays on
/// the computer.
struct Entry {
    name: Vec<u16>,
    id: PSID,
}

impl Entry {
    fn new() -> io::Result<Self> {
        // Another LANlah may be doing the same at the moment.
        let name = wide(format!("LANlah.Projector.{}", std::process::id()).as_ref());
        let (place, mut id) = (name.as_ptr(), ptr::null_mut());
        // SAFETY: All texts end with a zero, and there is room for the answer.
        let result = unsafe {
            // One that is still there from a computer that went off is as good as a new one.
            DeleteAppContainerProfile(place);
            CreateAppContainerProfile(place, place, place, ptr::null(), 0, &raw mut id)
        };
        if result < 0 {
            return Err(io::Error::from_raw_os_error(result));
        }
        Ok(Self { name, id })
    }
}

impl Drop for Entry {
    fn drop(&mut self) {
        // SAFETY: Both come from the system, which wants them back this way.
        unsafe {
            FreeSid(self.id);
            DeleteAppContainerProfile(self.name.as_ptr());
        }
    }
}

/// What the system should know about a process before there is one.
struct Attributes<'a> {
    /// The system says how much room it needs, and what it writes there is its business.
    list: Vec<usize>,
    values: PhantomData<&'a ()>,
}

impl<'a> Attributes<'a> {
    fn new(count: u32) -> io::Result<Self> {
        let mut size = 0;
        // SAFETY: Without a list, this only says how much room one needs.
        unsafe { InitializeProcThreadAttributeList(ptr::null_mut(), count, 0, &raw mut size) };
        let mut list = vec![0_usize; size.div_ceil(size_of::<usize>())];
        // SAFETY: The list is as large as the system has said.
        check(unsafe {
            InitializeProcThreadAttributeList(list.as_mut_ptr().cast(), count, 0, &raw mut size)
        })?;
        Ok(Self {
            list,
            values: PhantomData,
        })
    }

    /// The system only notes where the value is, so nobody may move it as long as there is a list.
    fn set<T: ?Sized>(&mut self, attribute: u32, value: &'a T) -> io::Result<()> {
        // SAFETY: The value is borrowed for as long as the list exists, and this is its size.
        check(unsafe {
            UpdateProcThreadAttribute(
                self.list.as_mut_ptr().cast(),
                0,
                attribute as usize,
                ptr::from_ref(value).cast(),
                size_of_val(value),
                ptr::null_mut(),
                ptr::null(),
            )
        })
    }
}

impl Drop for Attributes<'_> {
    fn drop(&mut self) {
        // SAFETY: The list was made by the system.
        unsafe { DeleteProcThreadAttributeList(self.list.as_mut_ptr().cast()) };
    }
}

/// A group for a single process. It does not get any company, never sees what was copied, and ends
/// together with whoever has this.
fn group() -> io::Result<OwnedHandle> {
    // SAFETY: Everything about it is as usual. What comes back belongs to nobody else.
    let group = unsafe {
        let group = CreateJobObjectW(ptr::null(), ptr::null());
        if group.is_null() {
            return Err(io::Error::last_os_error());
        }
        OwnedHandle::from_raw_handle(group)
    };
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_ACTIVE_PROCESS
        | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION
        | JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    limits.BasicLimitInformation.ActiveProcessLimit = 1;
    let clipboard = JOBOBJECT_BASIC_UI_RESTRICTIONS {
        UIRestrictionsClass: JOB_OBJECT_UILIMIT_READCLIPBOARD | JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
    };
    limit(&group, JobObjectExtendedLimitInformation, &limits)?;
    limit(&group, JobObjectBasicUIRestrictions, &clipboard)?;
    Ok(group)
}

fn limit<T>(group: &OwnedHandle, kind: JOBOBJECTINFOCLASS, limits: &T) -> io::Result<()> {
    let (place, size) = (ptr::from_ref(limits).cast(), size_of::<T>() as u32);
    // SAFETY: Every kind of limits comes with the structure that belongs to it.
    check(unsafe { SetInformationJobObject(group.as_raw_handle(), kind, place, size) })
}

/// A process behind walls. It ends together with this.
#[derive(Debug)]
pub(crate) struct Inmate {
    process: OwnedHandle,
    _group: OwnedHandle,
}

impl Drop for Inmate {
    fn drop(&mut self) {
        let process = self.process.as_raw_handle();
        // SAFETY: The process is still ours. It may have ended by itself, which is just as well.
        unsafe {
            TerminateProcess(process, 1);
            WaitForSingleObject(process, INFINITE);
        }
    }
}

/// What a program is started with. Its words are ours, so none of them needs special care.
fn line(program: &Path, words: &[OsString]) -> io::Result<Vec<u16>> {
    let mut line = OsString::from("\"");
    line.push(program);
    line.push("\"");
    for word in words {
        if word
            .encode_wide()
            .any(|unit| unit == b' '.into() || unit == b'"'.into())
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        line.push(" ");
        line.push(word);
    }
    Ok(wide(&line))
}

/// A folder that everybody reaches, for a process that is not allowed to be where this one is.
fn anywhere() -> io::Result<Vec<u16>> {
    let mut path = vec![0; 1024];
    // SAFETY: There is as much room as it says.
    let length = unsafe { GetSystemDirectoryW(path.as_mut_ptr(), path.len() as u32) };
    if length == 0 || length as usize >= path.len() {
        return Err(io::Error::last_os_error());
    }
    Ok(path)
}

/// What it knows about its surroundings: only what belongs to Windows, and nothing about the user.
/// For the three folders, the system puts in those of the container.
fn surroundings() -> Vec<u16> {
    const NAMES: [&str; 11] = [
        "LOCALAPPDATA",
        "NUMBER_OF_PROCESSORS",
        "OS",
        "PROCESSOR_ARCHITECTURE",
        "ProgramData",
        "ProgramFiles",
        "SystemDrive",
        "SystemRoot",
        "TEMP",
        "TMP",
        "windir",
    ];
    let known = NAMES.into_iter().filter_map(|name| {
        let mut line = OsString::from(name);
        line.push("=");
        line.push(env::var_os(name)?);
        Some(wide(&line))
    });
    known.flatten().chain([0]).collect()
}

/// Starts a program behind walls. It hears what is written into the first pipe, and what it says
/// comes out of the second one.
pub(crate) fn start(
    program: &Path,
    words: &[OsString],
    is_patient: bool,
) -> io::Result<(PipeWriter, PipeReader, Inmate)> {
    /// Everybody who starts one uses the same entry.
    static DOOR: Mutex<()> = Mutex::new(());

    let (ears, orders) = io::pipe()?;
    let (news, mouth) = io::pipe()?;
    let group = group()?;
    let _alone = DOOR.lock().unwrap_or_else(PoisonError::into_inner);
    let entry = Entry::new()?;
    let pipes = [ears.as_raw_handle(), mouth.as_raw_handle()];
    for pipe in pipes {
        // SAFETY: Both are open.
        check(unsafe { SetHandleInformation(pipe, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) })?;
    }
    let capabilities = SECURITY_CAPABILITIES {
        AppContainerSid: entry.id,
        ..SECURITY_CAPABILITIES::default()
    };
    let groups: [RawHandle; 1] = [group.as_raw_handle()];
    let mut attributes = Attributes::new(5)?;
    attributes.set(PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES, &capabilities)?;
    attributes.set(PROC_THREAD_ATTRIBUTE_JOB_LIST, &groups)?;
    attributes.set(PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY, &ALONE)?;
    attributes.set(PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY, &MITIGATIONS)?;
    // Nothing else that happens to be open right now goes to it.
    attributes.set(PROC_THREAD_ATTRIBUTE_HANDLE_LIST, &pipes)?;

    let mut about = STARTUPINFOEXW::default();
    about.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    about.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    (about.StartupInfo.hStdInput, about.StartupInfo.hStdOutput) = pipes.into();
    about.lpAttributeList = attributes.list.as_mut_ptr().cast::<c_void>();
    let (mut line, program) = (line(program, words)?, wide(program.as_os_str()));
    let (folder, surroundings) = (anywhere()?, surroundings());
    let priority = if is_patient {
        BELOW_NORMAL_PRIORITY_CLASS
    } else {
        0
    };
    let mut process = PROCESS_INFORMATION::default();
    // SAFETY: All texts end with a zero, the line may be changed, and everything that the
    // attributes speak about is still there.
    check(unsafe {
        CreateProcessW(
            program.as_ptr(),
            line.as_mut_ptr(),
            ptr::null(),
            ptr::null(),
            1,
            DETACHED_PROCESS | CREATE_UNICODE_ENVIRONMENT | EXTENDED_STARTUPINFO_PRESENT | priority,
            surroundings.as_ptr().cast(),
            folder.as_ptr(),
            &raw const about.StartupInfo,
            &raw mut process,
        )
    })?;
    // SAFETY: Both are new, and belong to nobody else.
    let process = unsafe {
        drop(OwnedHandle::from_raw_handle(process.hThread));
        OwnedHandle::from_raw_handle(process.hProcess)
    };
    let inmate = Inmate {
        process,
        _group: group,
    };
    Ok((orders, news, inmate))
}

/// Looks which walls there are. They were there before this process was.
pub(super) fn build() -> Walls {
    let mut token = ptr::null_mut();
    // SAFETY: There is room for the answer.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token) } == 0 {
        return Walls::default();
    }
    // SAFETY: It is new, and belongs to nobody else.
    let token = unsafe { OwnedHandle::from_raw_handle(token) };
    let (mut is_inside, mut length) = (0_u32, 0);
    // SAFETY: The answer is a number of this size.
    let is_known = unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenIsAppContainer,
            (&raw mut is_inside).cast(),
            size_of::<u32>() as u32,
            &raw mut length,
        )
    };
    if is_known != 0 && is_inside != 0 {
        Walls::ALL
    } else {
        Walls::default()
    }
}
