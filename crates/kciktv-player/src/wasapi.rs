//! WASAPI shared-mode, event-driven output in the device mix format as f32.

use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use windows::core::{HSTRING, PWSTR};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::KernelStreaming::WAVE_FORMAT_EXTENSIBLE;
use windows::Win32::Media::Multimedia::KSDATAFORMAT_SUBTYPE_IEEE_FLOAT;
use windows::Win32::System::Com::StructuredStorage::PropVariantClear;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED, STGM_READ,
};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::Win32::System::Variant::VT_LPWSTR;

use crate::sink::{AudioSink, SinkFormat};

/// Device buffer duration (100 ns units).
const BUFFER_HNS: i64 = 1_000_000;
/// Poll interval for default device changes.
const FOLLOW_EVERY: Duration = Duration::from_secs(1);

/// Initialises COM on the current thread for its lifetime.
pub struct ComScope(bool);

impl ComScope {
    pub fn new() -> Self {
        Self(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok())
    }
}

impl Drop for ComScope {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioDevice {
    pub id: String,
    pub name: String,
    pub default: bool,
}

/// The active output devices.
pub fn audio_devices() -> Result<Vec<AudioDevice>> {
    let _com = ComScope::new();
    unsafe {
        let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let default = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).and_then(|d| take_string(d.GetId()?)).ok();
        let collection = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        let mut devices = Vec::new();
        for i in 0..collection.GetCount()? {
            let device = collection.Item(i)?;
            let id = take_string(device.GetId()?)?;
            let name = friendly_name(&device).unwrap_or_else(|| id.clone());
            devices.push(AudioDevice { default: default.as_deref() == Some(id.as_str()), id, name });
        }
        Ok(devices)
    }
}

unsafe fn friendly_name(device: &IMMDevice) -> Option<String> {
    let store = device.OpenPropertyStore(STGM_READ).ok()?;
    let mut value = store.GetValue(&PKEY_Device_FriendlyName).ok()?;
    let inner = &value.Anonymous.Anonymous;
    let name = (inner.vt == VT_LPWSTR).then(|| inner.Anonymous.pwszVal.to_string().ok()).flatten();
    let _ = PropVariantClear(&mut value);
    name
}

unsafe fn take_string(text: PWSTR) -> windows::core::Result<String> {
    let result = text.to_string().map_err(|_| windows::core::Error::from_hresult(windows::Win32::Foundation::E_FAIL));
    CoTaskMemFree(Some(text.0 as _));
    result
}

/// Opens an output and fills it with silence without starting it. Returns the format and device id.
pub fn check_output(device: Option<&str>) -> Result<(SinkFormat, String)> {
    let _com = ComScope::new();
    let mut sink = WasapiSink::open(device)?;
    let space = sink.space()?;
    sink.write(&vec![0.0; space * sink.format.channels as usize])?;
    let queued = sink.queued()?;
    anyhow::ensure!(queued == space, "{queued} frames queued of {space} written");
    sink.flush()?;
    Ok((sink.format, sink.device_id.clone()))
}

pub type DeviceSink = WasapiSink;

pub struct WasapiSink {
    enumerator: IMMDeviceEnumerator,
    client: IAudioClient,
    render: IAudioRenderClient,
    event: HANDLE,
    format: SinkFormat,
    buffer: u32,
    latency: u32,
    written: u64,
    started: bool,
    /// Follow the default device when none was requested.
    follow: bool,
    device_id: String,
    checked: Instant,
}

unsafe impl Send for WasapiSink {}

impl WasapiSink {
    /// Opens `device`, or the default output. COM must be initialised on this thread.
    pub fn open(device: Option<&str>) -> Result<Self> {
        unsafe {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).context("device enumerator")?;
            let endpoint = match device {
                Some(id) => enumerator.GetDevice(&HSTRING::from(id)).context("audio device")?,
                None => enumerator.GetDefaultAudioEndpoint(eRender, eConsole).context("default audio device")?,
            };
            let device_id = take_string(endpoint.GetId()?)?;
            let client: IAudioClient = endpoint.Activate(CLSCTX_ALL, None).context("audio client")?;

            let mix = client.GetMixFormat().context("mix format")?;
            let (channels, rate) = ((*mix).nChannels as u32, (*mix).nSamplesPerSec);
            let mask = if (*mix).wFormatTag as u32 == WAVE_FORMAT_EXTENSIBLE {
                std::ptr::addr_of!((*(mix as *const WAVEFORMATEXTENSIBLE)).dwChannelMask).read_unaligned() as u64
            } else {
                0
            };
            CoTaskMemFree(Some(mix as _));

            let format = WAVEFORMATEXTENSIBLE {
                Format: WAVEFORMATEX {
                    wFormatTag: WAVE_FORMAT_EXTENSIBLE as u16,
                    nChannels: channels as u16,
                    nSamplesPerSec: rate,
                    nAvgBytesPerSec: rate * channels * 4,
                    nBlockAlign: (channels * 4) as u16,
                    wBitsPerSample: 32,
                    cbSize: (size_of::<WAVEFORMATEXTENSIBLE>() - size_of::<WAVEFORMATEX>()) as u16,
                },
                Samples: WAVEFORMATEXTENSIBLE_0 { wValidBitsPerSample: 32 },
                dwChannelMask: mask as u32,
                SubFormat: KSDATAFORMAT_SUBTYPE_IEEE_FLOAT,
            };
            let flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK
                | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
            client
                .Initialize(AUDCLNT_SHAREMODE_SHARED, flags, BUFFER_HNS, 0, &format.Format, None)
                .context("audio client initialise")?;
            let event = CreateEventW(None, false, false, None)?;
            let sink = Self {
                render: client.GetService().context("render client")?,
                buffer: client.GetBufferSize()?,
                latency: (client.GetStreamLatency().unwrap_or(0) * rate as i64 / 10_000_000) as u32,
                format: SinkFormat { rate, channels, mask },
                enumerator,
                client,
                event,
                written: 0,
                started: false,
                follow: device.is_none(),
                device_id,
                checked: Instant::now(),
            };
            sink.client.SetEventHandle(sink.event)?;
            Ok(sink)
        }
    }

    fn padding(&self) -> Result<u32> {
        Ok(unsafe { self.client.GetCurrentPadding() }?)
    }
}

impl AudioSink for WasapiSink {
    fn format(&self) -> SinkFormat {
        self.format
    }

    fn space(&mut self) -> Result<usize> {
        Ok((self.buffer - self.padding()?) as usize)
    }

    fn write(&mut self, samples: &[f32]) -> Result<()> {
        let frames = samples.len() / self.format.channels as usize;
        if frames == 0 {
            return Ok(());
        }
        unsafe {
            let data = self.render.GetBuffer(frames as u32)?;
            std::ptr::copy_nonoverlapping(samples.as_ptr(), data.cast::<f32>(), frames * self.format.channels as usize);
            self.render.ReleaseBuffer(frames as u32, 0)?;
        }
        self.written += frames as u64;
        Ok(())
    }

    fn queued(&mut self) -> Result<usize> {
        Ok(self.padding()? as usize)
    }

    fn latency(&self) -> usize {
        self.latency as usize
    }

    fn wait(&mut self, timeout: Duration) {
        unsafe { WaitForSingleObject(self.event, timeout.as_millis() as u32) };
    }

    fn start(&mut self) -> Result<()> {
        if !self.started {
            unsafe { self.client.Start() }?;
            self.started = true;
        }
        Ok(())
    }

    fn stop(&mut self) -> Result<()> {
        if self.started {
            unsafe { self.client.Stop() }?;
            self.started = false;
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<()> {
        let started = self.started;
        self.stop()?;
        let held = self.padding()?;
        unsafe { self.client.Reset() }?;
        self.written -= held as u64;
        if started {
            self.start()?;
        }
        Ok(())
    }

    fn played(&mut self) -> u64 {
        self.written - self.padding().unwrap_or(0) as u64
    }

    fn stale(&mut self) -> bool {
        if !self.follow || self.checked.elapsed() < FOLLOW_EVERY {
            return false;
        }
        self.checked = Instant::now();
        let current = unsafe { self.enumerator.GetDefaultAudioEndpoint(eRender, eConsole) };
        current.and_then(|d| unsafe { take_string(d.GetId()?) }).is_ok_and(|id| id != self.device_id)
    }
}

impl Drop for WasapiSink {
    fn drop(&mut self) {
        let _ = self.stop();
        unsafe {
            let _ = CloseHandle(self.event);
        }
    }
}
