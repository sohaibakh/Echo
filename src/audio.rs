//! Microphone recording.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{ErrorKind, FromSample, SampleFormat, SizedSample, StreamConfig};
use serde::Serialize;

use crate::config::Mic;

/// Loudness of the last few milliseconds, as f32 bits.
static LEVEL: AtomicU32 = AtomicU32::new(0);

/// How loud the open microphone is now: 0 (silence) to 1 (loud speech).
pub fn level() -> f32 {
    f32::from_bits(LEVEL.load(Ordering::Relaxed))
}

#[derive(Clone, Debug, Serialize)]
pub struct MicInfo {
    pub id: String,
    pub name: String,
    /// Windows uses it by default.
    pub default: bool,
}

/// The microphones connected now.
pub fn list() -> Vec<MicInfo> {
    let host = cpal::default_host();
    let default = host.default_input_device().and_then(|d| d.id().ok());
    let Ok(devices) = host.input_devices() else { return vec![] };
    devices
        .filter_map(|d| {
            let id = d.id().ok()?;
            Some(MicInfo { default: Some(&id) == default.as_ref(), id: id.to_string(), name: d.to_string() })
        })
        .collect()
}

#[derive(Default)]
struct Heard {
    mono: Vec<f32>, // at the device's rate
    error: Option<String>,
}

/// A recording in progress. The microphone is open only while this exists.
pub struct Recording {
    stream: cpal::Stream,
    /// Samples per second.
    pub rate: u32,
    heard: Arc<Mutex<Heard>>,
}

impl Recording {
    /// None, or a microphone that isn't connected now: the Windows default, looked up each time, so a headset just
    /// plugged in works.
    pub fn start(mic: Option<&Mic>) -> Result<Recording, String> {
        let host = cpal::default_host();
        let device = mic
            .and_then(|m| host.device_by_id(&m.id.parse().ok()?))
            .filter(|d| d.default_input_config().is_ok())
            .or_else(|| host.default_input_device())
            .ok_or("No microphone found")?;
        let supported = device.default_input_config().map_err(|e| format!("Microphone: {e}"))?;
        let config = supported.config();
        let heard = Arc::new(Mutex::new(Heard::default()));
        let build = match supported.sample_format() {
            SampleFormat::F32 => build::<f32>,
            SampleFormat::F64 => build::<f64>,
            SampleFormat::I16 => build::<i16>,
            SampleFormat::I24 => build::<cpal::I24>,
            SampleFormat::I32 => build::<i32>,
            SampleFormat::U8 => build::<u8>,
            f => return Err(format!("Microphone: unsupported sample format {f}")),
        };
        let rate = config.sample_rate;
        let stream = build(&device, config, heard.clone()).map_err(|e| format!("Microphone: {e}"))?;
        stream.play().map_err(|e| format!("Microphone: {e}"))?;
        Ok(Recording { stream, rate, heard })
    }

    /// The device stopped working, for example unplugged.
    pub fn failed(&self) -> bool {
        self.heard.lock().unwrap().error.is_some()
    }

    /// What was heard since the last call, mono.
    pub fn take(&self) -> Vec<f32> {
        std::mem::take(&mut self.heard.lock().unwrap().mono)
    }

    /// Closes the microphone. Returns what was heard since the last [`Self::take`], and the error that cut it short, if any.
    pub fn stop(self) -> (Vec<f32>, Option<String>) {
        drop(self.stream);
        let Heard { mono, error } = std::mem::take(&mut *self.heard.lock().unwrap());
        (mono, error)
    }
}

fn build<T: SizedSample>(device: &cpal::Device, config: StreamConfig, heard: Arc<Mutex<Heard>>) -> Result<cpal::Stream, cpal::Error>
where
    f32: FromSample<T>,
{
    let channels = config.channels as usize;
    let on_error = heard.clone();
    device.build_input_stream(
        config,
        move |data: &[T], _: &_| {
            let mono = &mut heard.lock().unwrap().mono;
            let before = mono.len();
            push_mono(mono, data, channels);
            LEVEL.store(loudness(&mono[before..]).to_bits(), Ordering::Relaxed);
        },
        move |e| match e.kind() {
            // the stream goes on after these
            ErrorKind::Xrun | ErrorKind::RealtimeDenied | ErrorKind::DeviceChanged => eprintln!("microphone: {e}"),
            _ => on_error.lock().unwrap().error = Some(e.to_string()),
        },
        None,
    )
}

/// 0 at -55 dB and below, 1 at -10 dB and above.
fn loudness(x: &[f32]) -> f32 {
    let power = x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32;
    ((10.0 * power.max(1e-10).log10() + 55.0) / 45.0).clamp(0.0, 1.0)
}

/// Appends interleaved samples, averaging the channels.
fn push_mono<T: SizedSample>(out: &mut Vec<f32>, data: &[T], channels: usize)
where
    f32: FromSample<T>,
{
    out.extend(data.chunks_exact(channels).map(|f| f.iter().map(|&s| f32::from_sample_(s)).sum::<f32>() / channels as f32));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixes_channels_and_converts() {
        let mut out = vec![];
        push_mono(&mut out, &[i16::MIN, i16::MIN, 16384, 0], 2);
        assert_eq!(out, [-1.0, 0.25]);
    }

    #[test]
    fn loudness_range() {
        assert_eq!(loudness(&[]), 0.0);
        assert_eq!(loudness(&[0.0; 10]), 0.0);
        assert_eq!(loudness(&[0.5; 10]), 1.0);
        assert!((0.4..0.6).contains(&loudness(&[0.02; 10])));
    }
}
