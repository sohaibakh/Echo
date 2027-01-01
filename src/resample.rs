//! Sample rate conversion to the 16 kHz the recognizer needs.

/// Sample rate of the recognizer.
pub const RATE: u32 = tinyasr::SAMPLE_RATE;

/// Windowed-sinc resampling, with everything above 8 kHz filtered out so it can't alias into the speech.
pub fn to_16k(x: &[f32], rate: u32) -> Vec<f32> {
    if rate == RATE || x.is_empty() {
        return x.to_vec();
    }
    // Output sample n lies at n * step / phases input samples.
    let g = gcd(rate, RATE);
    let (phases, step) = ((RATE / g) as usize, (rate / g) as usize);
    // Cutoff relative to the input's Nyquist frequency, a little low to leave room for the filter's slope.
    let cutoff = 0.92 * (RATE as f64 / rate as f64).min(1.0);
    let half = (16.0 / cutoff).ceil() as usize;

    // One filter per fractional position: input samples -(half - 1) ..= half around it.
    let filters: Vec<Vec<f32>> = (0..phases)
        .map(|p| {
            let frac = p as f64 / phases as f64;
            let h: Vec<f64> = (0..2 * half)
                .map(|k| {
                    let t = k as f64 - (half - 1) as f64 - frac;
                    let window = (std::f64::consts::FRAC_PI_2 * t / half as f64).cos().max(0.0).powi(2);
                    sinc(t * cutoff) * window
                })
                .collect();
            let sum: f64 = h.iter().sum();
            h.iter().map(|v| (v / sum) as f32).collect()
        })
        .collect();

    // silence around the edges, so every filter has all its samples
    let mut padded = vec![0.0; half - 1];
    padded.extend_from_slice(x);
    padded.resize(padded.len() + half + 1, 0.0);

    (0..(x.len() * phases).div_ceil(step))
        .map(|n| {
            let at = n * step;
            let input = &padded[at / phases..][..2 * half];
            input.iter().zip(&filters[at % phases]).map(|(a, b)| a * b).sum()
        })
        .collect()
}

fn sinc(x: f64) -> f64 {
    let x = x * std::f64::consts::PI;
    if x.abs() < 1e-9 { 1.0 } else { x.sin() / x }
}

fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 { a } else { gcd(b, a % b) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f32, rate: u32) -> Vec<f32> {
        (0..rate).map(|i| (std::f32::consts::TAU * hz * i as f32 / rate as f32).sin()).collect()
    }

    #[test]
    fn keeps_speech_frequencies() {
        for rate in [8000, 22050, 44100, 48000, 96000] {
            let y = to_16k(&tone(1000.0, rate), rate);
            assert_eq!(y.len(), 16000, "{rate}");
            let want = tone(1000.0, 16000);
            let worst = (200..15800).map(|i| (y[i] - want[i]).abs()).fold(0.0, f32::max);
            assert!(worst < 0.01, "{rate}: {worst}");
        }
    }

    #[test]
    fn removes_what_would_alias() {
        for rate in [44100, 48000] {
            let y = to_16k(&tone(10000.0, rate), rate);
            let peak = y[200..15800].iter().fold(0.0f32, |m, v| m.max(v.abs()));
            assert!(peak < 0.01, "{rate}: {peak}");
        }
    }

    #[test]
    fn passes_through() {
        assert_eq!(to_16k(&[0.1, 0.2], 16000), [0.1, 0.2]);
        assert!(to_16k(&[], 48000).is_empty());
    }
}
