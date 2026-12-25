//! Decodes the beginning of a stream into plain samples, for recognition instead of playback.

use std::time::Duration;

use reqwest::Client;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

use super::stream::{self, MediaSource, StreamBuffer, StreamReader};
use crate::error::{Error, Result};

/// Covers a whole Short or Reel; a longer video is judged by its beginning.
const MAX_SECONDS: u32 = 180;
const TIMEOUT: Duration = Duration::from_secs(60);
/// Enough to tell whether the server gives out the file at all.
const FIRST_BYTES: usize = 1024;

/// Downloads the beginning of a stream and returns it as mono samples at `rate`.
pub async fn listen(http: &Client, source: MediaSource, rate: u32) -> Result<Vec<f32>> {
    let buffer = StreamBuffer::new();
    tauri::async_runtime::spawn(stream::download(http.clone(), source, buffer.clone()));

    let downloaded = buffer.clone();
    let decoding = tauri::async_runtime::spawn_blocking(move || {
        downloaded.wait_for(FIRST_BYTES).map_err(Error::Unavailable)?;
        let (samples, source_rate) =
            decode(StreamReader::new(downloaded)).map_err(|e| Error::Decode(e.to_string()))?;
        Ok(resample(&samples, source_rate, rate))
    });
    let result = tokio::time::timeout(TIMEOUT, decoding).await;
    // Ends the download of a long video, or of one that stalled.
    buffer.cancel();

    result
        .map_err(|_| Error::Unavailable("the video takes too long to download".into()))?
        .map_err(|e| Error::Decode(e.to_string()))?
}

/// Decodes the audio track, mixed down to mono, and returns it with its sample rate.
fn decode(reader: StreamReader) -> std::result::Result<(Vec<f32>, u32), SymphoniaError> {
    let stream = MediaSourceStream::new(Box::new(reader), Default::default());
    let mut format = symphonia::default::get_probe()
        .format(&Hint::new(), stream, &FormatOptions::default(), &MetadataOptions::default())?
        .format;
    // The picture of a video is a track without a known codec.
    let track = format
        .tracks()
        .iter()
        .find(|track| track.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or(SymphoniaError::Unsupported("no audio track"))?;
    let track_id = track.id;
    let mut decoder = symphonia::default::get_codecs().make(&track.codec_params, &DecoderOptions::default())?;

    let mut samples = Vec::new();
    let mut rate = 0;
    while let Ok(packet) = format.next_packet() {
        if packet.track_id() != track_id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(decoded) => decoded,
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(err) => return Err(err),
        };

        let spec = *decoded.spec();
        let mut interleaved = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
        interleaved.copy_interleaved_ref(decoded);
        let channels = spec.channels.count();
        samples.extend(
            interleaved
                .samples()
                .chunks_exact(channels)
                .map(|frame| frame.iter().sum::<f32>() / channels as f32),
        );
        rate = spec.rate;
        if samples.len() >= (rate * MAX_SECONDS) as usize {
            break;
        }
    }
    Ok((samples, rate))
}

/// Averages the input over each output interval. Unlike interpolation, this also damps the
/// frequencies the lower rate cannot represent, which would fold back as noise.
fn resample(samples: &[f32], from: u32, to: u32) -> Vec<f32> {
    let step = f64::from(from) / f64::from(to);
    let count = (samples.len() as f64 / step) as usize;
    (0..count)
        .map(|i| {
            let (start, end) = (i as f64 * step, (i + 1) as f64 * step);
            let first = start as usize;
            let sum: f64 = (first..)
                .zip(&samples[first..])
                .take_while(|(index, _)| (*index as f64) < end)
                .map(|(index, sample)| {
                    let covered = end.min((index + 1) as f64) - start.max(index as f64);
                    f64::from(*sample) * covered
                })
                .sum();
            (sum / step) as f32
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resampling_averages_what_each_new_sample_covers() {
        assert_eq!(resample(&[1.0, 3.0, 5.0, 7.0], 32_000, 16_000), [2.0, 6.0]);
        assert_eq!(resample(&[0.0, 3.0, 6.0], 24_000, 16_000), [1.0, 5.0]);
        assert_eq!(resample(&[1.0, 2.0], 16_000, 16_000), [1.0, 2.0]);
        assert!(resample(&[], 44_100, 16_000).is_empty());
    }

    #[test]
    fn resampling_keeps_the_duration() {
        assert_eq!(resample(&[0.5; 44_100], 44_100, 16_000).len(), 16_000);
    }
}
