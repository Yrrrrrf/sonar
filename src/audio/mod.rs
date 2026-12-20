//! Audio I/O on top of `cpal`, plus terminal helpers for signal meters.

use std::error::Error;
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait};
use cpal::{SampleFormat, StreamConfig};
use dev_utils::{format::*, read_input};

pub mod capture;
pub mod playback;
pub mod signal;

/// Picks an `f32` stream configuration for `device`.
///
/// With `preferred_rate`, the first `f32` config range containing that rate is
/// used at that rate. Otherwise (or if none contains it) the device's default
/// rate is used when it supports `f32`, falling back to the first `f32` range
/// at the rate closest to 48 kHz. Fails if the device has no `f32` support.
pub fn stream_config(
    device: &cpal::Device,
    input: bool,
    preferred_rate: Option<u32>,
) -> Result<StreamConfig, Box<dyn Error>> {
    let ranges: Vec<_> = if input {
        device.supported_input_configs()?.collect()
    } else {
        device.supported_output_configs()?.collect()
    };
    let f32_ranges = || {
        ranges
            .iter()
            .filter(|r| r.sample_format() == SampleFormat::F32)
    };
    let contains = |r: &&cpal::SupportedStreamConfigRange, rate: u32| {
        (r.min_sample_rate()..=r.max_sample_rate()).contains(&rate)
    };

    let default_rate = if input {
        device.default_input_config()
    } else {
        device.default_output_config()
    }
    .map(|c| c.sample_rate())
    .ok();

    for rate in [preferred_rate, default_rate, Some(48_000)]
        .into_iter()
        .flatten()
    {
        if let Some(range) = f32_ranges().find(|r| contains(r, rate)) {
            return Ok((*range).with_sample_rate(rate).config());
        }
    }
    let range = f32_ranges()
        .next()
        .ok_or("device supports no f32 stream configuration")?;
    let rate = 48_000u32.clamp(range.min_sample_rate(), range.max_sample_rate());
    Ok((*range).with_sample_rate(rate).config())
}

/// Human-readable name of `device` (empty if the backend cannot describe it).
pub fn device_name(device: &cpal::Device) -> String {
    device
        .description()
        .map(|d| d.name().to_string())
        .unwrap_or_default()
}

pub fn list_audio_devices() -> Result<(), Box<dyn Error>> {
    let host = cpal::default_host();

    println!("Input devices:");
    let input_devices = host.input_devices()?;
    for (i, device) in input_devices.enumerate() {
        println!("{}: {}", i, device_name(&device));
    }

    println!("Output devices:");
    let output_devices = host.output_devices()?;
    for (i, device) in output_devices.enumerate() {
        println!("{}: {}", i, device_name(&device));
    }

    Ok(())
}

pub fn select_device(input: bool) -> Result<cpal::Device, Box<dyn Error>> {
    let host = cpal::default_host();
    let devices = if input {
        host.input_devices()?
    } else {
        host.output_devices()?
    };

    println!(
        "\n{}",
        format!(
            "Available {} Devices:",
            if input { "Input" } else { "Output" }
        )
        .color(BLUE)
        .style(Style::Bold)
    );

    let device_list: Vec<_> = devices.collect();
    for (idx, device) in device_list.iter().enumerate() {
        println!(
            "{}. {}",
            idx.to_string().color(GREEN),
            device_name(device).color(WHITE)
        );
    }

    loop {
        let choice = read_input::<usize>(Some("Select device number: "))?;
        if choice < device_list.len() {
            return Ok(device_list[choice].clone());
        }
        println!("Invalid selection. Try again.");
    }
}

// ? FORMAT RELATED FUNCTIONS
pub fn interpolate_color(value: f32, min: f32, max: f32) -> Color {
    let t = ((value - min) / (max - min)).clamp(0.0, 1.0);

    let colors = [
        (0.0, (0, 0, 255)),   // Blue
        (0.3, (0, 255, 0)),   // Green
        (0.6, (255, 255, 0)), // Yellow
        (1.0, (255, 0, 0)),   // Red
    ];

    let mut color1 = colors[0];
    let mut color2 = colors[1];

    for window in colors.windows(2) {
        if t >= window[0].0 && t <= window[1].0 {
            color1 = window[0];
            color2 = window[1];
            break;
        }
    }

    let factor = (t - color1.0) / (color2.0 - color1.0);

    let r = (color1.1.0 as f32 * (1.0 - factor) + color2.1.0 as f32 * factor) as u8;
    let g = (color1.1.1 as f32 * (1.0 - factor) + color2.1.1 as f32 * factor) as u8;
    let b = (color1.1.2 as f32 * (1.0 - factor) + color2.1.2 as f32 * factor) as u8;

    Color::from((r, g, b))
}

pub fn format_time(duration: Duration) -> String {
    let total_secs = duration.as_secs();
    let hours = total_secs / 3600;
    let minutes = (total_secs % 3600) / 60;
    let seconds = total_secs % 60;
    let millis = duration.subsec_millis();

    format!("[{:02}:{:02}:{:02}.{:03}]", hours, minutes, seconds, millis)
        .style(Style::Dim)
        .style(Style::Italic)
}

pub fn create_gradient_meter(value: f32, width: usize, peak_pos: Option<usize>) -> String {
    let meter_width = (value * width as f32 * 2.0).min(width as f32) as usize;
    let mut meter = String::with_capacity(width * 3);

    for i in 0..width {
        if i < meter_width {
            let segment_value = i as f32 / width as f32;
            let color = interpolate_color(segment_value, 0.0, 1.0);
            meter.push_str(&"█".color(color));
        } else if Some(i) == peak_pos {
            meter.push_str(&"╎".color(WHITE).style(Style::Bold)); // Peak indicator
        } else {
            meter.push(' ');
        }
    }
    format!("│{}│", meter)
}

pub fn format_signal_value(value: f32) -> String {
    format!("{:>10.8}", value)
        .color(interpolate_color(value, 0.0, 0.1))
        .style(Style::Bold)
        .to_string()
}
