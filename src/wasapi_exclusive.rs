//! Windows WASAPI Exclusive mode output stream for bit-perfect playback.
//!
//! Bypasses the Windows Audio Engine mixer (`audiosrv`), APOs, and OS resampling,
//! locking the DAC/endpoint to the track's native sample rate and best supported
//! sample format (32-bit float, 32/24-bit PCM, or 16-bit PCM).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::JoinHandle;

use rodio::mixer::MixerSource;
use windows::core::PCWSTR;
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Media::Audio::{
    eMultimedia, eRender, IAudioClient, IAudioRenderClient, IMMDevice, IMMDeviceEnumerator,
    MMDeviceEnumerator, AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED, AUDCLNT_E_DEVICE_INVALIDATED,
    AUDCLNT_SHAREMODE_EXCLUSIVE, AUDCLNT_STREAMFLAGS_EVENTCALLBACK, DEVICE_STATE_ACTIVE,
    WAVEFORMATEX, WAVEFORMATEXTENSIBLE, WAVEFORMATEXTENSIBLE_0,
};
use windows::Win32::Media::KernelStreaming::{KSDATAFORMAT_SUBTYPE_PCM, WAVE_FORMAT_EXTENSIBLE};
use windows::Win32::Media::Multimedia::KSDATAFORMAT_SUBTYPE_IEEE_FLOAT;

const SPEAKER_FRONT_LEFT: u32 = 0x1;
const SPEAKER_FRONT_RIGHT: u32 = 0x2;
const SPEAKER_FRONT_CENTER: u32 = 0x4;
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_MULTITHREADED, STGM_READ,
};
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForSingleObject};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SampleFmt {
    F32,
    I32,
    I24In32,
    I24,
    I16,
}

impl SampleFmt {
    fn bits_per_sample(self) -> u16 {
        match self {
            Self::F32 | Self::I32 | Self::I24In32 => 32,
            Self::I24 => 24,
            Self::I16 => 16,
        }
    }

    fn valid_bits(self) -> u16 {
        match self {
            Self::F32 | Self::I32 => 32,
            Self::I24In32 | Self::I24 => 24,
            Self::I16 => 16,
        }
    }

    fn is_float(self) -> bool {
        matches!(self, Self::F32)
    }

    fn subformat(self) -> windows::core::GUID {
        if self.is_float() {
            KSDATAFORMAT_SUBTYPE_IEEE_FLOAT
        } else {
            KSDATAFORMAT_SUBTYPE_PCM
        }
    }
}

pub struct ExclusiveStream {
    stop: Arc<AtomicBool>,
    event_raw: usize,
    thread: Option<JoinHandle<()>>,
    pub rate: u32,
    pub bits: u32,
    pub is_float: bool,
    pub latency_ms: u32,
}

impl Drop for ExclusiveStream {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if self.event_raw != 0 {
            unsafe {
                let _ = SetEvent(HANDLE(self.event_raw as *mut std::ffi::c_void));
            }
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl ExclusiveStream {
    pub fn open(
        device_name: Option<String>,
        want_rate: u32,
        want_channels: u16,
        slot: Arc<Mutex<Option<MixerSource>>>,
        on_error: impl Fn() + Send + 'static,
    ) -> Result<Self, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = stop.clone();
        let (tx, rx) = mpsc::channel::<Result<(usize, u32, u32, bool, u32), String>>();

        let thread = std::thread::Builder::new()
            .name("wasapi-exclusive".into())
            .spawn(move || {
                unsafe {
                    let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
                    let com_init = hr.is_ok();
                    let res = run_exclusive(
                        device_name.as_deref(),
                        want_rate,
                        want_channels,
                        slot,
                        stop_thread,
                        tx,
                        on_error,
                    );
                    if let Err(e) = res {
                        log::debug!("wasapi-exclusive: {e}");
                    }
                    if com_init {
                        CoUninitialize();
                    }
                }
            })
            .map_err(|e| format!("spawn thread: {e}"))?;

        match rx.recv() {
            Ok(Ok((event_raw, rate, bits, is_float, latency_ms))) => Ok(Self {
                stop,
                event_raw,
                thread: Some(thread),
                rate,
                bits,
                is_float,
                latency_ms,
            }),
            Ok(Err(e)) => {
                let _ = thread.join();
                Err(e)
            }
            Err(_) => {
                let _ = thread.join();
                Err("wasapi-exclusive thread exited before init".into())
            }
        }
    }
}

fn make_wave_format(rate: u32, channels: u16, fmt: SampleFmt) -> WAVEFORMATEXTENSIBLE {
    let bits = fmt.bits_per_sample();
    let block_align = channels * (bits / 8);
    let channel_mask = match channels {
        1 => SPEAKER_FRONT_CENTER,
        2 => SPEAKER_FRONT_LEFT | SPEAKER_FRONT_RIGHT,
        _ => 0,
    };
    WAVEFORMATEXTENSIBLE {
        Format: WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_EXTENSIBLE as u16,
            nChannels: channels,
            nSamplesPerSec: rate,
            nAvgBytesPerSec: rate * block_align as u32,
            nBlockAlign: block_align,
            wBitsPerSample: bits,
            cbSize: (std::mem::size_of::<WAVEFORMATEXTENSIBLE>() - std::mem::size_of::<WAVEFORMATEX>()) as u16,
        },
        Samples: WAVEFORMATEXTENSIBLE_0 {
            wValidBitsPerSample: fmt.valid_bits(),
        },
        dwChannelMask: channel_mask,
        SubFormat: fmt.subformat(),
    }
}

unsafe fn find_device(device_name: Option<&str>) -> Result<IMMDevice, String> {
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(|e| format!("IMMDeviceEnumerator: {e}"))?;
        if let Some(want) = device_name.filter(|s| !s.is_empty()) {
            if let Ok(coll) = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) {
                let count = coll.GetCount().unwrap_or(0);
                for i in 0..count {
                    if let Ok(dev) = coll.Item(i)
                        && let Ok(store) = dev.OpenPropertyStore(STGM_READ)
                        && let Ok(prop) = store.GetValue(&PKEY_Device_FriendlyName)
                        && let Ok(pwstr) = PropVariantToStringAlloc(&prop)
                    {
                        let name = pwstr.to_string().unwrap_or_default();
                        CoTaskMemFree(Some(pwstr.as_ptr() as *const _));
                        if name == want {
                            return Ok(dev);
                        }
                    }
                }
            }
        }
        enumerator
            .GetDefaultAudioEndpoint(eRender, eMultimedia)
            .map_err(|e| format!("GetDefaultAudioEndpoint: {e}"))
    }
}

unsafe fn negotiate_format(client: &IAudioClient, rate: u32, channels: u16) -> Result<(SampleFmt, WAVEFORMATEXTENSIBLE), String> {
    let candidates = [
        SampleFmt::F32,
        SampleFmt::I32,
        SampleFmt::I24In32,
        SampleFmt::I24,
        SampleFmt::I16,
    ];
    for fmt in candidates {
        let wf = make_wave_format(rate, channels, fmt);
        let hr = unsafe { client.IsFormatSupported(AUDCLNT_SHAREMODE_EXCLUSIVE, &wf.Format, None) };
        if hr.is_ok() {
            return Ok((fmt, wf));
        }
    }
    Err(format!("no exclusive format supported at {rate} Hz / {channels} ch"))
}

unsafe fn init_client_aligned(
    device: &IMMDevice,
    wf: &WAVEFORMATEXTENSIBLE,
) -> Result<(IAudioClient, u32), String> {
    unsafe {
        let mut client: IAudioClient = device
            .Activate(CLSCTX_ALL, None)
            .map_err(|e| format!("Activate IAudioClient: {e}"))?;
        let mut default_period: i64 = 0;
        let mut _min_period: i64 = 0;
        client
            .GetDevicePeriod(Some(&mut default_period), Some(&mut _min_period))
            .map_err(|e| format!("GetDevicePeriod: {e}"))?;

        let flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK;
        let hr = client.Initialize(
            AUDCLNT_SHAREMODE_EXCLUSIVE,
            flags,
            default_period,
            default_period,
            &wf.Format,
            None,
        );
        if let Err(e) = hr {
            if e.code() == AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED {
                let frames = client.GetBufferSize().map_err(|e| format!("GetBufferSize: {e}"))?;
                let aligned_period =
                    ((10_000_000.0 * frames as f64 / wf.Format.nSamplesPerSec as f64) + 0.5) as i64;
                client = device
                    .Activate(CLSCTX_ALL, None)
                    .map_err(|e| format!("Re-activate IAudioClient: {e}"))?;
                client
                    .Initialize(
                        AUDCLNT_SHAREMODE_EXCLUSIVE,
                        flags,
                        aligned_period,
                        aligned_period,
                        &wf.Format,
                        None,
                    )
                    .map_err(|e| format!("Initialize aligned: {e}"))?;
            } else {
                return Err(format!("Initialize exclusive: {e}"));
            }
        }
        let buffer_frames = client.GetBufferSize().map_err(|e| format!("GetBufferSize: {e}"))?;
        Ok((client, buffer_frames))
    }
}

unsafe fn run_exclusive(
    device_name: Option<&str>,
    want_rate: u32,
    want_channels: u16,
    slot: Arc<Mutex<Option<MixerSource>>>,
    stop: Arc<AtomicBool>,
    ready_tx: mpsc::Sender<Result<(usize, u32, u32, bool, u32), String>>,
    on_error: impl Fn() + Send + 'static,
) -> Result<(), String> {
    unsafe {
        let device = match find_device(device_name) {
            Ok(d) => d,
            Err(e) => {
                let _ = ready_tx.send(Err(e.clone()));
                return Err(e);
            }
        };
        let probe_client: IAudioClient = match device.Activate(CLSCTX_ALL, None) {
            Ok(c) => c,
            Err(e) => {
                let msg = format!("Activate probe: {e}");
                let _ = ready_tx.send(Err(msg.clone()));
                return Err(msg);
            }
        };
        let (fmt, wf) = match negotiate_format(&probe_client, want_rate, want_channels) {
            Ok(v) => v,
            Err(e) => {
                let _ = ready_tx.send(Err(e.clone()));
                return Err(e);
            }
        };
        drop(probe_client);

        let (client, buffer_frames) = match init_client_aligned(&device, &wf) {
            Ok(v) => v,
            Err(e) => {
                let _ = ready_tx.send(Err(e.clone()));
                return Err(e);
            }
        };

        let event = match CreateEventW(None, false, false, PCWSTR::null()) {
            Ok(ev) => ev,
            Err(e) => {
                let msg = format!("CreateEventW: {e}");
                let _ = ready_tx.send(Err(msg.clone()));
                return Err(msg);
            }
        };
        if let Err(e) = client.SetEventHandle(event) {
            let _ = CloseHandle(event);
            let msg = format!("SetEventHandle: {e}");
            let _ = ready_tx.send(Err(msg.clone()));
            return Err(msg);
        }
        let render: IAudioRenderClient = match client.GetService() {
            Ok(r) => r,
            Err(e) => {
                let _ = CloseHandle(event);
                let msg = format!("GetService IAudioRenderClient: {e}");
                let _ = ready_tx.send(Err(msg.clone()));
                return Err(msg);
            }
        };

        // Pre-fill initial buffer with silence before Start().
        if let Ok(ptr) = render.GetBuffer(buffer_frames) {
            let bytes = buffer_frames as usize * wf.Format.nBlockAlign as usize;
            std::ptr::write_bytes(ptr, 0, bytes);
            let _ = render.ReleaseBuffer(buffer_frames, 0);
        }

        let mut source = match slot.lock().unwrap().take() {
            Some(s) => s,
            None => {
                let _ = CloseHandle(event);
                let msg = "mixer source not available in slot".to_owned();
                let _ = ready_tx.send(Err(msg.clone()));
                return Err(msg);
            }
        };

        if let Err(e) = client.Start() {
            *slot.lock().unwrap() = Some(source);
            let _ = CloseHandle(event);
            let msg = format!("IAudioClient::Start: {e}");
            let _ = ready_tx.send(Err(msg.clone()));
            return Err(msg);
        }

        let latency_ms = (buffer_frames as u64 * 1000 / want_rate.max(1) as u64) as u32;
        let _ = ready_tx.send(Ok((
            event.0 as usize,
            want_rate,
            fmt.valid_bits() as u32,
            fmt.is_float(),
            latency_ms,
        )));

        let channels = want_channels as usize;
        let mut device_lost = false;
        while !stop.load(Ordering::Acquire) {
            let w = WaitForSingleObject(event, 2000);
            if stop.load(Ordering::Acquire) {
                break;
            }
            if w != WAIT_OBJECT_0 {
                continue;
            }
            match render.GetBuffer(buffer_frames) {
                Ok(ptr) => {
                    write_samples(ptr, buffer_frames as usize * channels, fmt, &mut source);
                    if let Err(e) = render.ReleaseBuffer(buffer_frames, 0) {
                        if e.code() == AUDCLNT_E_DEVICE_INVALIDATED {
                            device_lost = true;
                        }
                        break;
                    }
                }
                Err(e) => {
                    if e.code() == AUDCLNT_E_DEVICE_INVALIDATED {
                        device_lost = true;
                    }
                    break;
                }
            }
        }

        // Drain one silent buffer before Stop() to prevent pop/click on sink switch.
        if let Ok(ptr) = render.GetBuffer(buffer_frames) {
            let bytes = buffer_frames as usize * wf.Format.nBlockAlign as usize;
            std::ptr::write_bytes(ptr, 0, bytes);
            let _ = render.ReleaseBuffer(buffer_frames, 0);
        }
        let _ = client.Stop();
        *slot.lock().unwrap() = Some(source);
        let _ = CloseHandle(event);
        if device_lost && !stop.load(Ordering::Acquire) {
            on_error();
        }
        Ok(())
    }
}

unsafe fn write_samples(ptr: *mut u8, total_samples: usize, fmt: SampleFmt, source: &mut MixerSource) {
    unsafe {
        match fmt {
            SampleFmt::F32 => {
                let out = std::slice::from_raw_parts_mut(ptr as *mut f32, total_samples);
                for dst in out {
                    *dst = source.next().unwrap_or(0.0).clamp(-1.0, 1.0);
                }
            }
            SampleFmt::I32 => {
                let out = std::slice::from_raw_parts_mut(ptr as *mut i32, total_samples);
                for dst in out {
                    let s = source.next().unwrap_or(0.0).clamp(-1.0, 1.0);
                    *dst = (s as f64 * 2_147_483_647.0).round() as i32;
                }
            }
            SampleFmt::I24In32 => {
                let out = std::slice::from_raw_parts_mut(ptr as *mut i32, total_samples);
                for dst in out {
                    let s = source.next().unwrap_or(0.0).clamp(-1.0, 1.0);
                    let q = (s as f64 * 8_388_607.0).round() as i32;
                    *dst = q << 8;
                }
            }
            SampleFmt::I24 => {
                let out = std::slice::from_raw_parts_mut(ptr, total_samples * 3);
                for chunk in out.chunks_exact_mut(3) {
                    let s = source.next().unwrap_or(0.0).clamp(-1.0, 1.0);
                    let q = (s as f64 * 8_388_607.0).round() as i32;
                    let b = q.to_le_bytes();
                    chunk[0] = b[0];
                    chunk[1] = b[1];
                    chunk[2] = b[2];
                }
            }
            SampleFmt::I16 => {
                let out = std::slice::from_raw_parts_mut(ptr as *mut i16, total_samples);
                for dst in out {
                    let s = source.next().unwrap_or(0.0).clamp(-1.0, 1.0);
                    *dst = (s * 32_767.0).round() as i16;
                }
            }
        }
    }
}
