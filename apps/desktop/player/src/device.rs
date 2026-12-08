//! The sound device, through `cpal`: ALSA on Linux, CoreAudio on macOS,
//! WASAPI on Windows.
//!
//! The device is opened at 48 kHz, the rate Opus decodes to, so nothing
//! is resampled here. A device that cannot do 48 kHz is refused, and
//! the app says so. (Resampling for such a device is not built.)

use std::sync::mpsc;
use std::thread::JoinHandle;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample, StreamConfig};

use crate::{Renderer, RATE};

/// An open sound device playing what a [`Renderer`] gives. Dropping it
/// closes the device.
pub struct Device {
    stop: Option<mpsc::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

/// Why there is no sound.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DeviceError {
    /// The machine has no sound output.
    #[error("there is no sound output on this machine")]
    None,
    /// The output cannot play at 48 kHz.
    #[error("the sound output cannot play at 48 kHz")]
    Rate,
    /// The output could not be opened.
    #[error("the sound output could not be opened: {0}")]
    Open(String),
}

fn stream<T>(
    device: &cpal::Device,
    config: StreamConfig,
    renderer: Renderer,
) -> Result<cpal::Stream, DeviceError>
where
    T: SizedSample + FromSample<f32>,
{
    let channels = usize::from(config.channels);
    // Filled by the renderer, then converted to what the device takes.
    let mut scratch: Vec<f32> = Vec::new();
    device
        .build_output_stream(
            config,
            move |out: &mut [T], _: &cpal::OutputCallbackInfo| {
                scratch.resize(out.len(), 0.0);
                renderer.render(&mut scratch, channels);
                for (to, from) in out.iter_mut().zip(&scratch) {
                    *to = T::from_sample(*from);
                }
            },
            // An underrun or a device that went away: the next callback,
            // or the next start of the app, puts it right. There is
            // nobody to tell from here.
            |_| {},
            None,
        )
        .map_err(|error| DeviceError::Open(error.to_string()))
}

fn open(renderer: Renderer) -> Result<cpal::Stream, DeviceError> {
    let device = cpal::default_host()
        .default_output_device()
        .ok_or(DeviceError::None)?;
    let supported = device
        .supported_output_configs()
        .map_err(|error| DeviceError::Open(error.to_string()))?;
    // Stereo in floating point if it can be had; then stereo; then
    // anything that plays at 48 kHz.
    let best = supported
        .filter(|range| range.min_sample_rate() <= RATE && RATE <= range.max_sample_rate())
        .min_by_key(|range| {
            (
                range.channels() != 2,
                range.sample_format() != SampleFormat::F32,
                range.channels(),
            )
        })
        .ok_or(DeviceError::Rate)?
        .with_sample_rate(RATE);
    let format = best.sample_format();
    let config: StreamConfig = best.into();
    let stream = match format {
        SampleFormat::F32 => stream::<f32>(&device, config, renderer),
        SampleFormat::I16 => stream::<i16>(&device, config, renderer),
        SampleFormat::I32 => stream::<i32>(&device, config, renderer),
        SampleFormat::U16 => stream::<u16>(&device, config, renderer),
        SampleFormat::I8 => stream::<i8>(&device, config, renderer),
        SampleFormat::U8 => stream::<u8>(&device, config, renderer),
        SampleFormat::F64 => stream::<f64>(&device, config, renderer),
        other => Err(DeviceError::Open(format!("sample format {other}"))),
    }?;
    stream
        .play()
        .map_err(|error| DeviceError::Open(error.to_string()))?;
    Ok(stream)
}

impl Device {
    /// Opens the machine's default sound output and plays `renderer`
    /// through it.
    pub fn open(renderer: Renderer) -> Result<Self, DeviceError> {
        // A stream may not leave the thread it was made on, so it gets
        // one of its own, which keeps it until told to stop.
        let (stop, stopped) = mpsc::channel::<()>();
        let (opened, result) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("supersonic-sound".into())
            .spawn(move || match open(renderer) {
                Ok(stream) => {
                    opened.send(Ok(())).ok();
                    // Until the sender is dropped or says so.
                    stopped.recv().ok();
                    drop(stream);
                }
                Err(error) => {
                    opened.send(Err(error)).ok();
                }
            })
            .map_err(|error| DeviceError::Open(error.to_string()))?;
        match result.recv() {
            Ok(Ok(())) => Ok(Self {
                stop: Some(stop),
                thread: Some(thread),
            }),
            Ok(Err(error)) => Err(error),
            Err(_) => Err(DeviceError::Open("the sound thread ended".into())),
        }
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        self.stop.take();
        if let Some(thread) = self.thread.take() {
            thread.join().ok();
        }
    }
}
