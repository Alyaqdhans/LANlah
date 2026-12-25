//! Hears what single programs play.
//!
//! Windows knows since version 2004 of Windows 10 which program every sound comes
//! from, and passes them on before they are mixed: those of one program, or those
//! of all others.

use std::mem::ManuallyDrop;
use std::process;
use std::sync::OnceLock;
use std::sync::mpsc;
use std::time::Duration;

use windows::Win32::Foundation::{E_UNEXPECTED, HANDLE, WAIT_FAILED};
use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
    AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_LOOPBACK, AUDIOCLIENT_ACTIVATION_PARAMS,
    AUDIOCLIENT_ACTIVATION_PARAMS_0, AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
    AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS, ActivateAudioInterfaceAsync,
    IActivateAudioInterfaceCompletionHandler, IAudioCaptureClient, IAudioClient,
    PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE,
    PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE, VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
    WAVEFORMATEX,
};
use windows::Win32::System::Com::StructuredStorage::{
    PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0,
};
use windows::Win32::System::Com::{BLOB, CoIncrementMTAUsage};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::Win32::System::Variant::VT_BLOB;
use windows::core::{Error, HRESULT, IUnknown, Interface, Owned, Result};

use self::bell::Bell;
use super::{Origin, Sample};
use crate::RATE;

/// How much Windows keeps for us, in units of 100 nanoseconds. More than usual, so
/// that nothing is lost while a game uses the whole processor.
const ROOM: i64 = 2_000_000;
/// Samples as numbers with a floating point.
const FLOATING: u16 = 3;

mod bell {
    #![expect(clippy::inline_always, reason = "written by the macro")]

    use std::sync::mpsc::Sender;

    use windows::Win32::Media::Audio::{
        IActivateAudioInterfaceAsyncOperation, IActivateAudioInterfaceCompletionHandler,
        IActivateAudioInterfaceCompletionHandler_Impl,
    };
    use windows::core::{Ref, Result, implement};

    /// Is told when Windows is ready.
    #[implement(IActivateAudioInterfaceCompletionHandler)]
    pub(super) struct Bell(pub(super) Sender<()>);

    impl IActivateAudioInterfaceCompletionHandler_Impl for Bell_Impl {
        fn ActivateCompleted(&self, _: Ref<IActivateAudioInterfaceAsyncOperation>) -> Result<()> {
            // Nobody waits any more if it took too long.
            let _ = self.0.send(());
            Ok(())
        }
    }
}

/// Hears what programs play.
pub(crate) struct Tap {
    client: IAudioClient,
    sounds: IAudioCaptureClient,
    /// Set whenever there is something new.
    news: Owned<HANDLE>,
}

impl Tap {
    pub(crate) fn open(origin: &Origin) -> Result<Self> {
        static IS_READY: OnceLock<bool> = OnceLock::new();
        // Lets all threads that do not say anything else use such objects. It stays
        // like that, because nobody knows which thread is the last one.
        // SAFETY: A plain call.
        IS_READY.get_or_init(|| unsafe { CoIncrementMTAUsage() }.is_ok());

        let client = activate(origin)?;
        let format = WAVEFORMATEX {
            wFormatTag: FLOATING,
            nChannels: 2,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * size_of::<Sample>() as u32,
            nBlockAlign: size_of::<Sample>() as u16,
            wBitsPerSample: 32,
            cbSize: 0,
        };
        let flags = AUDCLNT_STREAMFLAGS_LOOPBACK
            | AUDCLNT_STREAMFLAGS_EVENTCALLBACK
            | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM;
        // SAFETY: The format outlives the call, and the event is only closed after
        // the client was stopped.
        unsafe {
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                flags,
                ROOM,
                0,
                &raw const format,
                None,
            )?;
            let news = Owned::new(CreateEventW(None, false, false, None)?);
            client.SetEventHandle(*news)?;
            let sounds = client.GetService()?;
            client.Start()?;
            Ok(Self {
                client,
                sounds,
                news,
            })
        }
    }

    pub(crate) fn listen(&mut self, hear: &mut dyn FnMut(&[Sample])) -> Result<()> {
        // SAFETY: Windows lends the samples until they are given back, and says how
        // many there are. Their format is the one that was asked for.
        unsafe {
            if WaitForSingleObject(*self.news, 100) == WAIT_FAILED {
                return Err(Error::from_thread());
            }
            while self.sounds.GetNextPacketSize()? > 0 {
                let (mut data, mut length, mut flags) = (std::ptr::null_mut(), 0, 0);
                self.sounds.GetBuffer(
                    &raw mut data,
                    &raw mut length,
                    &raw mut flags,
                    None,
                    None,
                )?;
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                    hear(&vec![Sample::default(); length as usize]);
                } else {
                    hear(std::slice::from_raw_parts(data.cast(), length as usize));
                }
                self.sounds.ReleaseBuffer(length)?;
            }
        }
        Ok(())
    }
}

impl Drop for Tap {
    fn drop(&mut self) {
        // SAFETY: A plain call. It fails only if nothing is played anyway.
        let _ = unsafe { self.client.Stop() };
    }
}

/// Asks for the sounds of some programs.
fn activate(origin: &Origin) -> Result<IAudioClient> {
    let (process, mode) = match origin {
        Origin::Program(process) => (*process, PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE),
        _ => (
            process::id(),
            PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE,
        ),
    };
    let mut wish = AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                TargetProcessId: process,
                ProcessLoopbackMode: mode,
            },
        },
    };
    let blob = BLOB {
        cbSize: size_of_val(&wish) as u32,
        pBlobData: (&raw mut wish).cast(),
    };
    // It would give back memory that is not its own when it is dropped.
    let wish = ManuallyDrop::new(PROPVARIANT {
        Anonymous: PROPVARIANT_0 {
            Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 {
                vt: VT_BLOB,
                Anonymous: PROPVARIANT_0_0_0 { blob },
                ..PROPVARIANT_0_0::default()
            }),
        },
    });
    let (sender, answer) = mpsc::channel();
    let bell: IActivateAudioInterfaceCompletionHandler = Bell(sender).into();
    // SAFETY: Everything that the pointers lead to outlives the calls, and what the
    // operation made is only taken once.
    unsafe {
        let operation = ActivateAudioInterfaceAsync(
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
            &IAudioClient::IID,
            Some(&raw const *wish),
            &bell,
        )?;
        if answer.recv_timeout(Duration::from_secs(5)).is_err() {
            return Err(Error::new(E_UNEXPECTED, "Windows does not answer"));
        }
        let (mut result, mut client): (_, Option<IUnknown>) = (HRESULT::default(), None);
        operation.GetActivateResult(&raw mut result, &raw mut client)?;
        result.ok()?;
        client.ok_or_else(Error::empty)?.cast()
    }
}
