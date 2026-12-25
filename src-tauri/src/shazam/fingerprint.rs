//! The audio fingerprint Shazam searches by: spectral peaks that stand out in a recording.
//!
//! Follows SongRec (https://github.com/marin-m/SongRec, GPL-3.0-or-later), which worked out
//! both the peak selection and the binary format.

use std::f32::consts::TAU;

use symphonia::core::dsp::complex::Complex;
use symphonia::core::dsp::fft::Fft;

/// Recordings must be mono and sampled at this rate.
pub const SAMPLE_RATE: u32 = 16_000;

const FFT_SIZE: usize = 2048;
const SPECTRUM_BINS: usize = FFT_SIZE / 2 + 1;
/// Samples between two consecutive spectra.
const HOP: usize = 128;
/// Magnitudes are defined for 16-bit samples.
const SAMPLE_SCALE: f32 = 32_768.0;
const POWER_SCALE: f32 = 131_072.0;
const MIN_POWER: f32 = 1.0 / 64.0;

/// Spectra a peak is compared with on each side, 0.36 seconds.
const TIME_REACH: usize = 45;
const TIME_NEIGHBOURS: [isize; 14] = [-45, -38, -31, -24, -17, -10, -7, 1, 4, 11, 18, 25, 32, 39];
const BIN_NEIGHBOURS: [isize; 8] = [-10, -7, -4, -3, 1, 2, 5, 8];
/// Neighbouring bins are taken from slightly before the peak.
const BIN_NEIGHBOURS_TIME: isize = -3;

/// Bins around 250 to 5500 Hz, the range the four bands cover.
const PEAK_BINS: std::ops::RangeInclusive<usize> = 31..=705;
/// Peak positions are refined to 1/64 of a bin.
const BIN_FRACTIONS: usize = 64;
const HZ_PER_FRACTION: f32 = SAMPLE_RATE as f32 / (FFT_SIZE * BIN_FRACTIONS) as f32;
const BANDS: usize = 4;

const MAGIC: u32 = 0xcafe_2580;
const HEADER_MAGIC: u32 = 0x9411_9c00;
const SAMPLE_RATE_ID: u32 = 3 << 27;
const HEADER_MODE: u32 = (15 << 19) + 0x4_0000;
const PEAKS_TAG: u32 = 0x4000_0000;
const BAND_TAG: u32 = 0x6003_0040;
/// Precedes an absolute position when the next peak is too far for a one-byte offset.
const LONG_GAP: u8 = 0xff;

struct Peak {
    /// Index of the spectrum the peak was found in.
    time: u32,
    magnitude: u16,
    /// Frequency in fractions of a bin.
    position: u16,
}

type Bands = [Vec<Peak>; BANDS];
type Spectrum = Vec<f32>;

/// Fingerprint of a recording, or `None` when nothing stands out, as in silence.
pub fn signature(samples: &[f32]) -> Option<Vec<u8>> {
    let bands = find_peaks(&power_spectra(samples));
    if bands.iter().all(Vec::is_empty) {
        return None;
    }
    Some(encode(&bands, samples.len()))
}

fn power_spectra(samples: &[f32]) -> Vec<Spectrum> {
    let fft = Fft::new(FFT_SIZE);
    let hann: Vec<f32> = (1..=FFT_SIZE)
        .map(|i| 0.5 - 0.5 * (TAU * i as f32 / (FFT_SIZE + 1) as f32).cos())
        .collect();

    samples
        .windows(FFT_SIZE)
        .step_by(HOP)
        .map(|frame| {
            let mut spectrum: Vec<Complex> = frame
                .iter()
                .zip(&hann)
                .map(|(sample, weight)| Complex::new(sample * SAMPLE_SCALE * weight, 0.0))
                .collect();
            fft.fft_inplace(&mut spectrum);
            spectrum[..SPECTRUM_BINS]
                .iter()
                .map(|bin| (bin.re * bin.re + bin.im * bin.im) / POWER_SCALE)
                .collect()
        })
        .collect()
}

/// Raises every value to the strongest of its close successors in frequency and time, so
/// that a single comparison covers a whole neighbourhood.
fn spread(spectra: &[Spectrum]) -> Vec<Spectrum> {
    let across_bins: Vec<Spectrum> = spectra
        .iter()
        .map(|spectrum| {
            (0..spectrum.len())
                .map(|bin| spectrum[bin..].iter().take(3).copied().fold(0.0, f32::max))
                .collect()
        })
        .collect();

    (0..across_bins.len())
        .map(|time| {
            let mut spectrum = across_bins[time].clone();
            for later in [1, 3, 6].iter().filter_map(|ahead| across_bins.get(time + ahead)) {
                for (value, other) in spectrum.iter_mut().zip(later) {
                    *value = value.max(*other);
                }
            }
            spectrum
        })
        .collect()
}

fn find_peaks(spectra: &[Spectrum]) -> Bands {
    let spread = spread(spectra);
    let mut bands = Bands::default();

    let end = spectra.len().saturating_sub(TIME_REACH);
    for (time, spectrum) in spectra[..end].iter().enumerate() {
        let level = |offset: isize, bin: usize| {
            time.checked_add_signed(offset)
                .and_then(|time| spread.get(time))
                .map_or(0.0, |neighbour| neighbour[bin])
        };

        for bin in PEAK_BINS {
            let power = spectrum[bin];
            let is_peak = power > MIN_POWER
                && power >= level(BIN_NEIGHBOURS_TIME, bin - 1)
                && BIN_NEIGHBOURS
                    .iter()
                    .all(|&offset| power > level(BIN_NEIGHBOURS_TIME, bin.wrapping_add_signed(offset)))
                && TIME_NEIGHBOURS.iter().all(|&offset| power > level(offset, bin - 1));
            if !is_peak {
                continue;
            }

            let [below, peak, above] = [bin - 1, bin, bin + 1].map(|bin| magnitude(spectrum[bin]));
            let shift = (above - below) * 32.0 / (2.0 * peak - below - above);
            let position = (bin * BIN_FRACTIONS).wrapping_add_signed(shift as isize);
            if let Some(band) = band_of(position) {
                bands[band].push(Peak {
                    time: time as u32,
                    magnitude: peak as u16,
                    position: position as u16,
                });
            }
        }
    }
    bands
}

fn magnitude(power: f32) -> f32 {
    power.max(MIN_POWER).ln() * 1477.3 + 6144.0
}

fn band_of(position: usize) -> Option<usize> {
    match (position as f32 * HZ_PER_FRACTION) as u32 {
        250..=519 => Some(0),
        520..=1449 => Some(1),
        1450..=3499 => Some(2),
        3500..=5500 => Some(3),
        _ => None,
    }
}

fn encode(bands: &Bands, sample_count: usize) -> Vec<u8> {
    let mut peaks = Vec::new();
    for (tag, band) in (BAND_TAG..).zip(bands).filter(|(_, band)| !band.is_empty()) {
        let data = encode_band(band);
        peaks.extend(tag.to_le_bytes());
        peaks.extend((data.len() as u32).to_le_bytes());
        peaks.extend(data);
        peaks.resize(peaks.len().next_multiple_of(4), 0);
    }

    let size = peaks.len() as u32 + 8;
    let duration = sample_count as u32 + SAMPLE_RATE * 24 / 100;
    let header = [
        size,
        HEADER_MAGIC,
        0,
        0,
        0,
        SAMPLE_RATE_ID,
        0,
        0,
        duration,
        HEADER_MODE,
        PEAKS_TAG,
        size,
    ];
    let mut content: Vec<u8> = header.into_iter().flat_map(u32::to_le_bytes).collect();
    content.extend(peaks);

    let mut signature = MAGIC.to_le_bytes().to_vec();
    signature.extend(crc32fast::hash(&content).to_le_bytes());
    signature.extend(content);
    signature
}

fn encode_band(peaks: &[Peak]) -> Vec<u8> {
    let mut data = Vec::new();
    let mut last = 0;
    for peak in peaks {
        if peak.time - last >= u32::from(LONG_GAP) {
            data.push(LONG_GAP);
            data.extend(peak.time.to_le_bytes());
            last = peak.time;
        }
        data.push((peak.time - last) as u8);
        data.extend(peak.magnitude.to_le_bytes());
        data.extend(peak.position.to_le_bytes());
        last = peak.time;
    }
    data
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEADER_SIZE: usize = 56;

    #[test]
    fn a_plucked_note_is_the_strongest_peak() {
        const NOTE_HZ: f32 = 1000.0;
        const START: f32 = 1.0;
        let samples: Vec<f32> = (0..SAMPLE_RATE * 3)
            .map(|i| i as f32 / SAMPLE_RATE as f32 - START)
            .map(|time| if time < 0.0 { 0.0 } else { (TAU * NOTE_HZ * time).sin() * (-10.0 * time).exp() })
            .collect();

        let bands = find_peaks(&power_spectra(&samples));
        let strongest = bands.iter().flatten().max_by_key(|peak| peak.magnitude).unwrap();
        let hz = f32::from(strongest.position) * HZ_PER_FRACTION;
        assert!((hz - NOTE_HZ).abs() < 5.0, "{hz} Hz");
        let seconds = strongest.time as f32 * HOP as f32 / SAMPLE_RATE as f32;
        assert!((seconds - START).abs() < 0.1, "{seconds} s");
    }

    #[test]
    fn silence_has_no_signature() {
        assert_eq!(signature(&[0.0; SAMPLE_RATE as usize * 3]), None);
        assert_eq!(signature(&[]), None);
    }

    #[test]
    fn encodes_near_and_far_peaks() {
        let mut bands = Bands::default();
        bands[1] = vec![
            Peak { time: 3, magnitude: 0x1234, position: 0x2010 },
            Peak { time: 300, magnitude: 1, position: 2 },
        ];
        let signature = encode(&bands, SAMPLE_RATE as usize);
        let word = |index: usize| u32::from_le_bytes(signature[index * 4..][..4].try_into().unwrap());

        assert_eq!(word(0), MAGIC);
        assert_eq!(word(1), crc32fast::hash(&signature[8..]));
        assert_eq!(word(2) as usize, signature.len() - HEADER_SIZE + 8);
        assert_eq!(word(10), 19_840);
        assert_eq!(
            signature[HEADER_SIZE..],
            [
                0x41, 0x00, 0x03, 0x60, 15, 0, 0, 0, // second band, size of its peaks
                3, 0x34, 0x12, 0x10, 0x20, // three spectra after the start
                0xff, 0x2c, 0x01, 0, 0, 0, 1, 0, 2, 0, // too far for an offset, so at 300
                0, // padding
            ]
        );
    }
}
