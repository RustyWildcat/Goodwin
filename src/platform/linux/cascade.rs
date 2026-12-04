use std::{
    ffi::OsStr,
    fs::File,
    io::{self, Read, Write},
    path::Path,
};

use goodwin_error::{Context, Result, ensure};
use goodwin_plugin::{
    audio::{PcmAudio, wav_header},
    provider::{Capability, MAX_RECORDING_BYTES},
};

use super::home_server::wire::REPLY_HZ;
use crate::{
    assistant::Engine, config::Config, plugins::Plugins, providers::Provider, station::Player,
    voice_core::CAPTURE_HZ, wav,
};

pub(super) enum Request<'a> {
    Wav { input: &'a OsStr, output: &'a OsStr },
    Voice,
    Text,
}

fn read_limited(input: impl Read, limit: usize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    input.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= limit, "Cascade input exceeds size limit");
    Ok(bytes)
}

pub(super) async fn run(dir: &Path, request: Request<'_>) -> Result<()> {
    let config = Config::load(dir)?;
    let engine = &config.settings.assistant;
    ensure!(
        !matches!(request, Request::Voice) || engine.engine == Engine::Pipeline,
        "Select a cascade assistant"
    );
    let pipeline = &engine.pipeline;
    let plugins = Plugins::new(dir, Player::new());
    if matches!(request, Request::Text) {
        plugins.restore_selected(&[&pipeline.chat.provider]).await;
    } else {
        plugins
            .restore_selected(&[
                &pipeline.transcription.provider,
                &pipeline.chat.provider,
                &pipeline.speech.provider,
            ])
            .await;
    }
    let result = execute(&plugins, &config, request).await;
    plugins.shutdown().await;
    result
}

async fn execute(plugins: &Plugins, config: &Config, request: Request<'_>) -> Result<()> {
    let engine = &config.settings.assistant;
    let languages = config.settings.languages;
    let resolve = |capability| {
        engine.resolve(plugins, capability).map_err(|_| {
            goodwin_error::report!(
                "Provider {} is unavailable",
                engine.pipeline.get(capability).provider
            )
        })
    };
    let chat = resolve(Capability::Chat)?;
    let recording = match request {
        Request::Text => {
            let text = String::from_utf8(read_limited(io::stdin(), 16_384)?)?;
            ensure!(!text.trim().is_empty(), "Empty chat request");
            let instructions = languages.chat_instructions(&config.system_prompt);
            let reply = chat.reply(&text, &instructions, Vec::new(), None).await?;
            io::stdout().write_all(reply.as_bytes())?;
            return Ok(());
        }
        Request::Voice => {
            let pcm = read_limited(io::stdin(), MAX_RECORDING_BYTES - 44)?;
            let mut wav = Vec::with_capacity(44 + pcm.len());
            wav.extend(wav_header(CAPTURE_HZ, 1, pcm.len())?);
            wav.extend(pcm);
            wav
        }
        Request::Wav { input, .. } => {
            let wav = read_limited(File::open(input)?, MAX_RECORDING_BYTES)?;
            wav::check_recording(&wav)?;
            wav
        }
    };
    let transcription = resolve(Capability::Transcription)?;
    let speech = resolve(Capability::Speech)?;
    let text = transcription
        .transcribe(&recording, languages.transcription.as_str())
        .await
        .context("Transcribe recording")?;
    ensure!(!text.is_empty(), "No speech was transcribed");
    let instructions = languages.voice_instructions(&config.system_prompt);
    let reply = chat
        .reply(&text, &instructions, Vec::new(), None)
        .await
        .context("Generate an answer")?;
    if let Request::Wav { output, .. } = request {
        std::fs::write(
            output,
            speech
                .synthesize_wav(&reply)
                .await
                .context("Synthesize the answer")?,
        )?;
    } else {
        write_reply(&speech, &reply, engine.pipeline.speech_streaming).await?;
    }
    Ok(())
}

async fn write_reply(speech: &Provider, text: &str, streaming: bool) -> Result<()> {
    let mut output = io::BufWriter::new(io::stdout().lock());
    let mut converter = MonoReply::default();
    if streaming && let Some(mut stream) = speech.stream_speech(text)? {
        while let Some(audio) = stream.next().await? {
            converter.write(&audio, &mut output)?;
            output.flush()?;
        }
    } else {
        converter.write(&speech.synthesize_pcm(text).await?, &mut output)?;
    }
    converter.finish(&mut output)?;
    output.flush()?;
    Ok(())
}

// The home wire format is fixed. Keep the interpolation phase across provider
// chunks, including chunks that contain only one stereo frame.
#[derive(Default)]
struct MonoReply {
    previous: Option<i32>,
    phase: u32,
    rate: u32,
}

impl MonoReply {
    fn write(&mut self, audio: &PcmAudio, output: &mut impl Write) -> io::Result<()> {
        if audio.sample_rate == REPLY_HZ && audio.channels == 1 {
            return output.write_all(&audio.data);
        }
        self.rate = audio.sample_rate;
        for frame in audio.data.chunks_exact(usize::from(audio.channels) * 2) {
            let sample = |i| i32::from(i16::from_le_bytes([frame[i], frame[i + 1]]));
            let current = if audio.channels == 1 {
                sample(0)
            } else {
                (sample(0) + sample(2)) / 2
            };
            if let Some(previous) = self.previous.replace(current) {
                self.interval(previous, current, output)?;
            }
        }
        Ok(())
    }

    fn interval(&mut self, a: i32, b: i32, output: &mut impl Write) -> io::Result<()> {
        while self.phase < REPLY_HZ {
            let sample = a + (b - a) * self.phase as i32 / REPLY_HZ as i32;
            output.write_all(&(sample as i16).to_le_bytes())?;
            self.phase += self.rate;
        }
        self.phase -= REPLY_HZ;
        Ok(())
    }

    fn finish(&mut self, output: &mut impl Write) -> io::Result<()> {
        if let Some(last) = self.previous.take() {
            self.interval(last, last, output)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stereo_chunks_share_one_resampling_clock_and_keep_the_final_frame() {
        let mut reply = MonoReply::default();
        let mut bytes = Vec::new();
        for pair in [[100i16, -100], [200, 400], [800, 400]] {
            reply
                .write(
                    &PcmAudio {
                        sample_rate: 16_000,
                        channels: 2,
                        data: pair.into_iter().flat_map(i16::to_le_bytes).collect(),
                    },
                    &mut bytes,
                )
                .unwrap();
        }
        reply.finish(&mut bytes).unwrap();
        assert_eq!(
            bytes,
            [0i16, 200, 400, 600, 600]
                .into_iter()
                .flat_map(i16::to_le_bytes)
                .collect::<Vec<_>>()
        );
    }
}
