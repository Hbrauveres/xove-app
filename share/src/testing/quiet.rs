//! A program that plays, as far as Windows knows, and is never heard: only silence goes out, and it's said to be silence.
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::JoinHandle,
    time::Duration,
};
use windows::{
    Win32::{
        Foundation::ERROR_NOT_FOUND,
        Media::Audio::*,
        System::Com::{
            CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, STGM_READ,
        },
    },
    core::Result,
};

pub struct Quiet {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Quiet {
    /// None on a PC with no digital output.
    pub fn play() -> Option<Self> {
        let (tell, told) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let stops = stop.clone();
        let thread = std::thread::spawn(move || {
            // SAFETY: plain calls, whose answers are checked, all on this thread.
            let opened = unsafe { open() };
            let _ = tell.send(opened.is_ok());
            let Ok((client, out, room)) = opened else { return };
            while !stops.load(Ordering::Relaxed) {
                // SAFETY: as above. What's asked for is given back at once, as silence, whatever is in it.
                unsafe {
                    let free = room - client.GetCurrentPadding().unwrap_or(room);
                    if free > 0 && out.GetBuffer(free).is_ok() {
                        let _ = out.ReleaseBuffer(free, AUDCLNT_BUFFERFLAGS_SILENT.0 as u32);
                    }
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            // SAFETY: as above.
            let _ = unsafe { client.Stop() };
        });
        told.recv().is_ok_and(|opened| opened).then_some(Self {
            stop,
            thread: Some(thread),
        })
    }
}

/// A digital output, which seldom has anything on it. Never the one the person hears: opening earphones wakes them, or takes
/// them from a phone, and a screen that sleeps keeps whoever opens it waiting.
///
/// SAFETY: on a thread that said COINIT_MULTITHREADED.
unsafe fn nobodys(devices: &IMMDeviceEnumerator) -> Result<IMMDevice> {
    // SAFETY: said above. The key is there all the time.
    unsafe {
        let all = devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        for at in 0..all.GetCount()? {
            let device = all.Item(at)?;
            let about = device.OpenPropertyStore(STGM_READ)?;
            let kind = about.GetValue(&PKEY_AudioEndpoint_FormFactor)?;
            if u32::try_from(&kind).is_ok_and(|kind| kind == SPDIF.0 as u32) {
                return Ok(device);
            }
        }
    }
    Err(ERROR_NOT_FOUND.into())
}

/// SAFETY: on the thread that uses what it gives.
unsafe fn open() -> Result<(IAudioClient, IAudioRenderClient, u32)> {
    // SAFETY: said above. The format is Windows' memory, let go of once.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = nobodys(&devices)?;
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
        let format = client.GetMixFormat()?;
        let made = client.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 1_000_000, 0, format, None);
        CoTaskMemFree(Some(format.cast()));
        made?;
        let (out, room) = (
            client.GetService::<IAudioRenderClient>()?,
            client.GetBufferSize()?,
        );
        // Before it starts, so nothing else is ever in it.
        out.GetBuffer(room)?;
        out.ReleaseBuffer(room, AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)?;
        client.Start()?;
        Ok((client, out, room))
    }
}

impl Drop for Quiet {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
