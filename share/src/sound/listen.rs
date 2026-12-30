//! One program's sound, as Windows records it: with the ones it opened, and nobody else's.
use anyhow::{Context, Result, bail};
use std::{mem::ManuallyDrop, sync::mpsc, time::Duration};
use windows::{
    Win32::{
        Foundation::HANDLE,
        Media::Audio::*,
        System::{
            Com::{BLOB, StructuredStorage::*},
            Threading::CreateEventW,
            Variant::VT_BLOB,
        },
    },
    core::{HRESULT, Interface, Owned, Ref, implement},
};
use xove_core::sound::{RATE, Voice};

/// Samples as numbers from -1 to 1. It has no name in the part of Windows' list that's here.
const FLOATS: u16 = 3;
/// How long Windows may take to answer.
const PATIENCE: Duration = Duration::from_secs(2);
/// Windows keeps this much while it isn't read, in its own unit, a tenth of a millionth of a second.
const KEPT: i64 = 2_000_000;

pub struct Listener {
    client: IAudioClient,
    reader: IAudioCaptureClient,
    /// Windows says here that there's something. It's looked at a hundred times a second anyway, but the way without it is
    /// not one that Windows describes for this.
    _comes: Owned<HANDLE>,
}

// SAFETY: Windows lets any thread of the ones that said COINIT_MULTITHREADED call these. Every one that has it did (`with_com`),
// and one at a time reads from it.
unsafe impl Send for Listener {}

/// Hears from Windows when it's done, on a thread of Windows' own.
#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Told(mpsc::Sender<()>);

impl IActivateAudioInterfaceCompletionHandler_Impl for Told_Impl {
    fn ActivateCompleted(&self, _: Ref<IActivateAudioInterfaceAsyncOperation>) -> windows::core::Result<()> {
        let _ = self.0.send(());
        Ok(())
    }
}

impl Listener {
    /// It waits for Windows for a moment: not for the thread that adds up. An error on a Windows older than build 20348.
    pub fn start(process: u32) -> Result<Self> {
        // SAFETY: plain calls, whose answers are checked; what's passed lives through each.
        unsafe {
            let client = client(process)?;
            // Windows makes any sound into this one. It can't be asked for its own, as it can for a real device.
            let about = WAVEFORMATEX {
                wFormatTag: FLOATS,
                nChannels: 2,
                nSamplesPerSec: RATE,
                nAvgBytesPerSec: RATE * 8,
                nBlockAlign: 8,
                wBitsPerSample: 32,
                cbSize: 0,
            };
            let how = AUDCLNT_STREAMFLAGS_LOOPBACK
                | AUDCLNT_STREAMFLAGS_EVENTCALLBACK
                | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM;
            client
                .Initialize(AUDCLNT_SHAREMODE_SHARED, how, KEPT, 0, &about, None)
                .context("this sound can't be recorded")?;
            let comes = Owned::new(CreateEventW(None, false, false, None)?);
            client.SetEventHandle(*comes)?;
            let reader = client.GetService()?;
            client.Start()?;
            Ok(Self {
                client,
                reader,
                _comes: comes,
            })
        }
    }

    /// What came since the last time.
    pub fn read(&self, into: &mut Voice) -> Result<()> {
        // SAFETY: what Windows gives is there until it's given back, `count` moments of two samples each.
        unsafe {
            while self.reader.GetNextPacketSize()? > 0 {
                let (mut data, mut count, mut flags) = (std::ptr::null_mut(), 0, 0);
                self.reader
                    .GetBuffer(&mut data, &mut count, &mut flags, None, None)?;
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                    into.came(std::iter::repeat_n([0.0; 2], count as usize));
                } else {
                    let samples = std::slice::from_raw_parts(data.cast::<[f32; 2]>(), count as usize);
                    into.came(samples.iter().copied());
                }
                self.reader.ReleaseBuffer(count)?;
            }
        }
        Ok(())
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        // SAFETY: nobody reads from it after this.
        let _ = unsafe { self.client.Stop() };
    }
}

unsafe fn client(process: u32) -> Result<IAudioClient> {
    // Not on the stack: Windows may still read it if it's given up on.
    let what = Box::new(AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                TargetProcessId: process,
                ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
            },
        },
    });
    let what = Box::into_raw(what);
    // Never let go of by Windows' own way for these, which would take `what` for its own memory.
    let asked = Box::into_raw(Box::new(ManuallyDrop::new(PROPVARIANT {
        Anonymous: PROPVARIANT_0 {
            Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 {
                vt: VT_BLOB,
                Anonymous: PROPVARIANT_0_0_0 {
                    blob: BLOB {
                        cbSize: size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32,
                        pBlobData: what.cast(),
                    },
                },
                ..Default::default()
            }),
        },
    })));
    let (tell, told) = mpsc::channel();
    let told_by: IActivateAudioInterfaceCompletionHandler = Told(tell).into();
    // SAFETY: both are whole, and stay until Windows said that it's done, or for ever when it doesn't.
    let doing = unsafe {
        ActivateAudioInterfaceAsync(
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
            &IAudioClient::IID,
            Some(asked.cast_const().cast()),
            &told_by,
        )
    };
    if doing.is_ok() && told.recv_timeout(PATIENCE).is_err() {
        bail!("Windows didn't answer");
    }
    // SAFETY: made just above, and Windows is done with both.
    unsafe {
        drop(Box::from_raw(asked));
        drop(Box::from_raw(what));
    }
    let (mut answer, mut client) = (HRESULT(0), None);
    // SAFETY: the two places are ours.
    unsafe {
        doing
            .context("this Windows can't record a program")?
            .GetActivateResult(&mut answer, &mut client)?
    };
    answer.ok().context("this Windows can't record a program")?;
    Ok(client.context("Windows gave nothing")?.cast()?)
}
