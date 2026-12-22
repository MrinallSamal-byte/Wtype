//! The native audio stream stays on its worker thread. GTK never waits for device
//! discovery, initialization, stream destruction or WAV encoding.
use crate::{
    audio::{Recorder, Tap},
    Error, Result,
};
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    mpsc, Arc, OnceLock,
};
use std::time::Duration;

static DEVICE_BUSY: AtomicBool = AtomicBool::new(false);
struct DeviceLease;
impl Drop for DeviceLease {
    fn drop(&mut self) {
        DEVICE_BUSY.store(false, Ordering::Release);
    }
}
#[derive(Default)]
struct Status {
    ready: AtomicBool,
    failed: AtomicBool,
    full: AtomicBool,
    frames: AtomicUsize,
    cancelled: AtomicBool,
    tap: OnceLock<Tap>,
}
pub trait CaptureDevice: 'static {
    fn frames(&self) -> usize;
    fn failed(&self) -> bool;
    fn full(&self) -> bool;
    fn finish(self) -> Result<Vec<u8>>;
    fn tap(&self) -> Option<Tap> {
        None
    }
}
impl CaptureDevice for Recorder {
    fn frames(&self) -> usize {
        self.frames()
    }
    fn failed(&self) -> bool {
        self.failed()
    }
    fn full(&self) -> bool {
        self.full()
    }
    fn finish(self) -> Result<Vec<u8>> {
        self.stop()
    }
    fn tap(&self) -> Option<Tap> {
        Some(Recorder::tap(self))
    }
}
pub struct Capture {
    status: Arc<Status>,
    stop: mpsc::Sender<()>,
    result: mpsc::Receiver<Result<Vec<u8>>>,
}
impl Capture {
    pub fn start(name: &str) -> Result<Self> {
        DEVICE_BUSY
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .map_err(|_| {
                Error::Invalid(
                    "The previous microphone session is still closing. Wait a moment and retry.",
                )
            })?;
        let name = name.to_owned();
        // The lease is created outside the thread so a failed spawn releases it.
        let lease = DeviceLease;
        Self::spawn(move || {
            let result = Recorder::start(&name);
            (result, lease)
        })
    }
    /// Factory seam for synthetic device initialization/disconnection tests.
    pub fn with_device<D: CaptureDevice>(
        factory: impl FnOnce() -> Result<D> + Send + 'static,
    ) -> Result<Self> {
        Self::spawn(move || (factory(), ()))
    }
    fn spawn<D: CaptureDevice, L: 'static>(
        factory: impl FnOnce() -> (Result<D>, L) + Send + 'static,
    ) -> Result<Self> {
        let status = Arc::new(Status::default());
        let worker_status = status.clone();
        let (stop, commands) = mpsc::channel();
        let (send, result) = mpsc::channel();
        std::thread::Builder::new()
            .name("wtype-voice-capture".into())
            .spawn(move || {
                let (device, _lease) = factory();
                if worker_status.cancelled.load(Ordering::Acquire) {
                    return;
                }
                let device = match device {
                    Ok(device) => device,
                    Err(error) => {
                        worker_status.failed.store(true, Ordering::Release);
                        let _ = send.send(Err(error));
                        return;
                    }
                };
                if let Some(tap) = device.tap() {
                    let _ = worker_status.tap.set(tap);
                }
                worker_status.ready.store(true, Ordering::Release);
                loop {
                    if worker_status.cancelled.load(Ordering::Acquire) {
                        return;
                    }
                    worker_status
                        .frames
                        .store(device.frames(), Ordering::Release);
                    worker_status.full.store(device.full(), Ordering::Release);
                    if device.failed() {
                        worker_status.failed.store(true, Ordering::Release);
                        let _ = send.send(Err(Error::Audio));
                        return;
                    }
                    match commands.recv_timeout(Duration::from_millis(20)) {
                        Ok(()) => {
                            if !worker_status.cancelled.load(Ordering::Acquire) {
                                let _ = send.send(device.finish());
                            }
                            return;
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected) => return,
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                    }
                }
            })
            .map_err(|_| Error::Audio)?;
        Ok(Self {
            status,
            stop,
            result,
        })
    }
    /// Handle that outlives `self`; yields the tap once the device is open.
    pub fn tap(&self) -> impl Fn() -> Option<Tap> + Send + 'static {
        let status = self.status.clone();
        move || status.tap.get().cloned()
    }
    pub fn ready(&self) -> bool {
        self.status.ready.load(Ordering::Acquire)
    }
    pub fn frames(&self) -> usize {
        self.status.frames.load(Ordering::Acquire)
    }
    pub fn failed(&self) -> bool {
        self.status.failed.load(Ordering::Acquire)
    }
    pub fn full(&self) -> bool {
        self.status.full.load(Ordering::Acquire)
    }
    /// Call on the pipeline worker, never GTK. A wedged driver has a bounded wait.
    pub fn stop(self) -> Result<Vec<u8>> {
        if self.stop.send(()).is_err() {
            return self.result.try_recv().unwrap_or(Err(Error::Audio));
        }
        self.result
            .recv_timeout(Duration::from_secs(5))
            .unwrap_or(Err(Error::Audio))
    }
}
impl Drop for Capture {
    fn drop(&mut self) {
        self.status.cancelled.store(true, Ordering::Release);
    }
}
