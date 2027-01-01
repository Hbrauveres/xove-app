//! A sound, as Windows records it: one program's and the ones it opened, or everyone's but Xovê's. Only the program that
//! records does this (`recorder.rs`): any of these calls may never come back.
use super::{
    apps::sessions,
    desk::Ears,
    programs,
    recorder::{Ear, ROUND},
};
use anyhow::{Context, Result, bail, ensure};
use std::{
    mem::ManuallyDrop,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::HANDLE,
        Media::Audio::*,
        System::{
            Com::{BLOB, COINIT_MULTITHREADED, CoInitializeEx, StructuredStorage::*},
            Threading::{
                CreateEventW, GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL,
                WaitForSingleObject,
            },
            Variant::VT_BLOB,
        },
    },
    core::{HRESULT, Interface, Owned, Ref, implement},
};
use xove_core::sound::{Process, RATE, Target};

/// Samples as numbers from -1 to 1. It has no name in the part of Windows' list that's here.
const FLOATS: u16 = 3;
/// How long Windows may take to say that it can record. Less than Xovê waits, so that the reason gets there.
const PATIENCE: Duration = Duration::from_secs(4);
/// Windows keeps this much while it isn't read, in its own unit, a tenth of a millionth of a second.
const KEPT: i64 = 2_000_000;

/// The sounds of this PC.
pub struct ThisPc;

impl Ears for ThisPc {
    type One = Listener;

    fn open(&self, target: Target, over: &AtomicBool) -> Result<Listener> {
        Listener::start(target, over)
    }

    fn heard(&self) -> Result<Vec<u32>> {
        let mut programs: Vec<_> = sessions()?.into_iter().map(|one| one.program).collect();
        programs.sort_unstable();
        programs.dedup();
        Ok(programs)
    }

    fn programs(&self) -> Result<Vec<Process>> {
        programs::all()
    }

    fn desktop(&self) -> Option<u32> {
        programs::desktop()
    }
}

/// All of it stays on the thread that started it.
pub struct Listener {
    client: IAudioClient,
    reader: IAudioCaptureClient,
    /// Windows says here that there's something. It's never read before that.
    comes: Owned<HANDLE>,
}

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
    /// An error on a Windows older than build 20348.
    pub fn start(target: Target, over: &AtomicBool) -> Result<Self> {
        // SAFETY: plain calls, whose answers are checked; what's passed lives through each.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
            let client = client(target, over)?;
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
                comes,
            })
        }
    }
}

impl Ear for Listener {
    fn wait(&mut self, at_most: Duration) {
        // SAFETY: the handle is ours.
        unsafe { WaitForSingleObject(*self.comes, at_most.as_millis() as u32) };
    }

    fn read(&mut self) -> Result<Option<Vec<[f32; 2]>>> {
        // SAFETY: what Windows gives is there until it's given back, `count` moments of two samples each.
        unsafe {
            if self.reader.GetNextPacketSize()? == 0 {
                return Ok(None);
            }
            let (mut data, mut count, mut flags) = (std::ptr::null_mut(), 0, 0);
            self.reader
                .GetBuffer(&mut data, &mut count, &mut flags, None, None)?;
            let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null();
            let samples = if silent {
                vec![[0.0; 2]; count as usize]
            } else {
                std::slice::from_raw_parts(data.cast::<[f32; 2]>(), count as usize).to_vec()
            };
            self.reader.ReleaseBuffer(count)?;
            Ok(Some(samples))
        }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        // SAFETY: nobody reads from it after this.
        let _ = unsafe { self.client.Stop() };
    }
}

/// SAFETY: on a thread that said COINIT_MULTITHREADED.
unsafe fn client(target: Target, over: &AtomicBool) -> Result<IAudioClient> {
    let (process, mode) = match target {
        Target::Program(id) => (id, PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE),
        // This program was opened by Xovê, so it goes with it.
        Target::AllButXove => (
            programs::opener()?,
            PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE,
        ),
    };
    // Not on the stack: Windows may still read it if it's given up on.
    let what = Box::new(AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                TargetProcessId: process,
                ProcessLoopbackMode: mode,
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
    if doing.is_ok() {
        let asked = Instant::now();
        while told.recv_timeout(ROUND).is_err() {
            ensure!(!over.load(Ordering::Acquire), "it was told to stop");
            if asked.elapsed() > PATIENCE {
                bail!("Windows didn't answer");
            }
        }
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
