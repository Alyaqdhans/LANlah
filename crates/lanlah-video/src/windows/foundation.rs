//! The functions of Media Foundation, the part of Windows that knows codecs.
//!
//! Some editions of Windows ("N") come without it, and LANlah has to start there
//! as well. So nothing is linked: the functions are looked up when they are needed
//! for the first time.

use std::ffi::c_void;
use std::sync::OnceLock;

use windows::Win32::Foundation::{ERROR_MOD_NOT_FOUND, LUID};
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use windows::Win32::Media::MediaFoundation::{
    IMFActivate, IMFAttributes, IMFDXGIDeviceManager, IMFMediaBuffer, IMFMediaType, IMFSample,
    MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, MF_VERSION, MFMediaType_Video, MFSTARTUP_LITE,
    MFT_CATEGORY_VIDEO_DECODER, MFT_CATEGORY_VIDEO_ENCODER, MFT_ENUM_ADAPTER_LUID, MFT_ENUM_FLAG,
    MFT_ENUM_FLAG_HARDWARE, MFT_ENUM_FLAG_SORTANDFILTER, MFT_ENUM_FLAG_SYNCMFT,
    MFT_REGISTER_TYPE_INFO, MFVideoFormat_AV1, MFVideoFormat_H264, MFVideoFormat_HEVC,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::core::{BOOL, Error, GUID, HRESULT, Interface, PCSTR, Result, w};

use crate::codec::VideoError;
use crate::format::Format;

type Raw = *mut c_void;

/// Declares functions by the names they have in the library, and looks them up.
macro_rules! functions {
    ($($name:ident($($argument:ty),*);)*) => {
        #[expect(non_snake_case, reason = "these are the names in the library")]
        struct Functions {
            $($name: unsafe extern "system" fn($($argument),*) -> HRESULT,)*
        }

        impl Functions {
            fn find() -> Option<Self> {
                let place = LOAD_LIBRARY_SEARCH_SYSTEM32;
                // SAFETY: The library stays loaded for good, and the functions
                // are declared like in the documentation of Windows.
                unsafe {
                    let library = LoadLibraryExW(w!("mfplat.dll"), None, place).ok()?;
                    Some(Self {
                        $($name: {
                            let name = concat!(stringify!($name), "\0");
                            let address = GetProcAddress(library, PCSTR(name.as_ptr()))?;
                            std::mem::transmute::<
                                unsafe extern "system" fn() -> isize,
                                unsafe extern "system" fn($($argument),*) -> HRESULT,
                            >(address)
                        },)*
                    })
                }
            }
        }
    };
}

functions! {
    MFStartup(u32, u32);
    MFShutdown();
    MFCreateAttributes(*mut Raw, u32);
    MFCreateDXGIDeviceManager(*mut u32, *mut Raw);
    MFCreateDXGISurfaceBuffer(*const GUID, Raw, u32, BOOL, *mut Raw);
    MFCreateMediaType(*mut Raw);
    MFCreateMemoryBuffer(u32, *mut Raw);
    MFCreateSample(*mut Raw);
    MFTEnum2(
        GUID,
        u32,
        *const MFT_REGISTER_TYPE_INFO,
        *const MFT_REGISTER_TYPE_INFO,
        Raw,
        *mut *mut Option<IMFActivate>,
        *mut u32
    );
}

fn functions() -> Result<&'static Functions> {
    static FUNCTIONS: OnceLock<Option<Functions>> = OnceLock::new();
    let missing = || {
        let code = ERROR_MOD_NOT_FOUND.to_hresult();
        Error::new(code, "Windows has come without Media Foundation")
    };
    FUNCTIONS
        .get_or_init(Functions::find)
        .as_ref()
        .ok_or_else(missing)
}

/// Lets a function make an object.
fn made<T: Interface>(make: impl FnOnce(&Functions, *mut Raw) -> HRESULT) -> Result<T> {
    let mut object = std::ptr::null_mut();
    make(functions()?, &raw mut object).ok()?;
    if object.is_null() {
        return Err(Error::empty());
    }
    // SAFETY: Every caller asks for the kind of object that its function makes,
    // and what it makes belongs to us.
    Ok(unsafe { T::from_raw(object) })
}

/// Gets everything ready. Has to be undone with [`shut_down`].
pub(super) fn start_up() -> std::result::Result<(), VideoError> {
    // SAFETY: A plain call.
    functions()
        .and_then(|library| unsafe { (library.MFStartup)(MF_VERSION, MFSTARTUP_LITE) }.ok())
        .map_err(|error| VideoError::Unsupported(error.to_string()))
}

pub(super) fn shut_down() {
    if let Ok(library) = functions() {
        // SAFETY: A plain call. Nothing can be done about it when it fails.
        let _ = unsafe { (library.MFShutdown)() };
    }
}

fn attributes() -> Result<IMFAttributes> {
    // SAFETY: The pointer leads to a variable that outlives the call.
    made(|library, object| unsafe { (library.MFCreateAttributes)(object, 1) })
}

/// Lends an adapter to codecs. The number is needed to say which one.
pub(super) fn manager() -> Result<(IMFDXGIDeviceManager, u32)> {
    let mut token = 0;
    let manager = made(|library, object| {
        // SAFETY: Both pointers lead to variables that outlive the call.
        unsafe { (library.MFCreateDXGIDeviceManager)(&raw mut token, object) }
    })?;
    Ok((manager, token))
}

/// A description of videos in a format.
pub(super) fn kind(format: &GUID) -> Result<IMFMediaType> {
    // SAFETY: The pointer leads to a variable that outlives the call.
    let kind: IMFMediaType =
        made(|library, object| unsafe { (library.MFCreateMediaType)(object) })?;
    // SAFETY: Both names outlive the calls.
    unsafe {
        kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        kind.SetGUID(&MF_MT_SUBTYPE, format)?;
    }
    Ok(kind)
}

/// Room in memory.
pub(super) fn room(size: usize) -> Result<IMFMediaBuffer> {
    // SAFETY: The pointer leads to a variable that outlives the call.
    made(|library, object| unsafe { (library.MFCreateMemoryBuffer)(size as u32, object) })
}

/// Memory that is filled with `parts`, one after the other.
pub(super) fn memory(parts: &[&[u8]]) -> Result<IMFMediaBuffer> {
    let size = parts.iter().map(|part| part.len()).sum();
    let buffer = room(size)?;
    // SAFETY: The memory is only written to between locking and unlocking it, and
    // it is as large as all parts together.
    unsafe {
        let mut start = std::ptr::null_mut();
        buffer.Lock(&raw mut start, None, None)?;
        let mut target = std::slice::from_raw_parts_mut(start, size);
        for part in parts {
            let (place, rest) = target.split_at_mut(part.len());
            place.copy_from_slice(part);
            target = rest;
        }
        buffer.Unlock()?;
        buffer.SetCurrentLength(size as u32)?;
    }
    Ok(buffer)
}

/// A texture the way codecs take it.
pub(super) fn surface(texture: &ID3D11Texture2D) -> Result<IMFMediaBuffer> {
    let buffer: IMFMediaBuffer = made(|library, object| {
        let (make, kind) = (library.MFCreateDXGISurfaceBuffer, &ID3D11Texture2D::IID);
        // SAFETY: The buffer keeps the texture alive.
        unsafe { make(kind, texture.as_raw(), 0, false.into(), object) }
    })?;
    // SAFETY: Plain calls.
    unsafe { buffer.SetCurrentLength(buffer.GetMaxLength()?)? };
    Ok(buffer)
}

/// A picture that contains what is in a buffer.
pub(super) fn sample(buffer: &IMFMediaBuffer) -> Result<IMFSample> {
    // SAFETY: The pointer leads to a variable that outlives the call.
    let sample: IMFSample = made(|library, object| unsafe { (library.MFCreateSample)(object) })?;
    // SAFETY: The sample keeps the buffer alive.
    unsafe { sample.AddBuffer(buffer)? };
    Ok(sample)
}

/// Lets `read` have a look at what is in a buffer.
pub(super) fn read<T>(buffer: &IMFMediaBuffer, read: impl FnOnce(&[u8]) -> T) -> Result<T> {
    // SAFETY: The memory is only read between locking and unlocking it, and only
    // as much of it as there is.
    unsafe {
        let (mut start, mut size) = (std::ptr::null_mut(), 0);
        buffer.Lock(&raw mut start, None, Some(&raw mut size))?;
        let result = read(std::slice::from_raw_parts(start, size as usize));
        buffer.Unlock()?;
        Ok(result)
    }
}

/// The name of a format.
pub(super) const fn name(format: Format) -> GUID {
    match format {
        Format::Av1 => MFVideoFormat_AV1,
        Format::Hevc => MFVideoFormat_HEVC,
        Format::H264 => MFVideoFormat_H264,
    }
}

/// All encoders of a graphics adapter for a format, the best one first.
pub(super) fn encoders(luid: LUID, format: Format) -> Result<Vec<IMFActivate>> {
    let wish = MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: name(format),
    };
    let flags = MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER;
    let attributes = attributes()?;
    // SAFETY: The number is lent for the call.
    unsafe {
        let name = std::slice::from_raw_parts((&raw const luid).cast::<u8>(), size_of::<LUID>());
        attributes.SetBlob(&MFT_ENUM_ADAPTER_LUID, name)?;
    }
    list(
        MFT_CATEGORY_VIDEO_ENCODER,
        flags,
        None,
        Some(&wish),
        &attributes,
    )
}

/// All decoders of the system for a format, the best one first.
pub(super) fn decoders(format: Format) -> Result<Vec<IMFActivate>> {
    let wish = MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: name(format),
    };
    let flags = MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_SORTANDFILTER;
    list(
        MFT_CATEGORY_VIDEO_DECODER,
        flags,
        Some(&wish),
        None,
        &attributes()?,
    )
}

fn list(
    category: GUID,
    flags: MFT_ENUM_FLAG,
    input: Option<&MFT_REGISTER_TYPE_INFO>,
    output: Option<&MFT_REGISTER_TYPE_INFO>,
    attributes: &IMFAttributes,
) -> Result<Vec<IMFActivate>> {
    let wish = |kind: Option<&MFT_REGISTER_TYPE_INFO>| {
        kind.map_or(std::ptr::null(), |kind| &raw const *kind)
    };
    let (mut list, mut count) = (std::ptr::null_mut::<Option<IMFActivate>>(), 0);
    // SAFETY: Everything that goes in outlives the call. The list belongs to us
    // afterwards: every entry is taken out of it once, and then its memory is
    // given back.
    unsafe {
        (functions()?.MFTEnum2)(
            category,
            flags.0 as u32,
            wish(input),
            wish(output),
            attributes.as_raw(),
            &raw mut list,
            &raw mut count,
        )
        .ok()?;
        let found = (0..count as usize)
            .filter_map(|place| (*list.add(place)).take())
            .collect();
        CoTaskMemFree(Some(list.cast()));
        Ok(found)
    }
}
