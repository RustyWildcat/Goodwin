use std::{sync::Arc, time::Duration};

use tokio::{
    sync::{mpsc, oneshot},
    time::timeout,
};

use crate::{
    providers::Provider,
    realtime::{Input, Reply, TurnInput},
    station::barge_in::{InterruptionDetector, PlaybackMonitor},
    station::{PcmStream, RecordingGain},
    voice_core::tools::TOOL_INSTRUCTIONS,
};

use super::{App, Failure, PlaybackMode, Stage};

pub(super) struct Interruption {
    monitor: Arc<PlaybackMonitor>,
    detector: InterruptionDetector,
    started: oneshot::Sender<mpsc::Receiver<Input>>,
}

impl Interruption {
    pub(super) fn reset_onset(&mut self) {
        self.detector = InterruptionDetector::default();
    }
}

impl App {
    pub(crate) fn interrupt_on_speech(
        &self,
        id: u64,
        frame: &[i16],
        gain: f32,
    ) -> Option<(mpsc::Sender<Input>, Vec<i16>)> {
        let mut runtime = self.runtime();
        if !runtime.microphone || *self.microphone_mute.borrow() {
            return None;
        }
        let turn = runtime
            .active
            .as_mut()
            .filter(|t| t.id == id && t.report.stage == Stage::Playing)?;
        turn.voice_request.as_ref()?.check().ok()?;
        let interruption = turn.interruption.as_mut()?;
        let onset = interruption
            .detector
            .listen(&interruption.monitor, frame, gain)?;
        let (tx, rx) = mpsc::channel(500);
        turn.interruption.take()?.started.send(rx).ok()?;
        self.stage_locked(&mut runtime, id, Stage::Recording);
        Some((tx, onset))
    }

    pub(crate) fn start_live_capture(self: &Arc<Self>, id: u64) -> mpsc::Sender<Input> {
        // A bounded queue lets capture continue during the handshake without blocking wake processing.
        let (tx, rx) = mpsc::channel(500);
        let app = self.clone();
        let home = self
            .runtime()
            .active
            .as_ref()
            .filter(|turn| turn.id == id)
            .and_then(|turn| {
                Some((
                    turn.home_voice.clone()?,
                    turn.voice_request.clone()?,
                    RecordingGain::new(
                        turn.request.settings.transcription_gain,
                        self.default_microphone_gain,
                    ),
                ))
            });
        tokio::spawn(async move {
            if let Some((link, request, gain)) = home {
                app.home_turn(link, request, rx, gain).await;
            } else {
                app.live_turn(id, TurnInput::Microphone(rx)).await;
            }
        });
        tx
    }

    async fn home_turn(
        &self,
        link: crate::platform::linux::home_server::voice::Link,
        request: crate::voice_core::VoiceRequest,
        mut input: mpsc::Receiver<Input>,
        gain: RecordingGain,
    ) {
        let id = request.id;
        loop {
            let work = async {
                let mut reply =
                    crate::platform::linux::home_server::voice::Reply::open(&link, input, gain)
                        .await
                        .map_err(|_| Failure::ProviderUnavailable)?;
                let first = reply
                    .next_pcm()
                    .await
                    .map_err(|_| Failure::ProviderFailed)?
                    .ok_or(Failure::ProviderFailed)?;
                self.play_interruptible(id, first, &mut reply)
                    .await
                    .map(|(next, _)| next)
            };
            let result = request.step(async {
                tokio::select! {
                    biased;
                    () = link.closed() => Err(Failure::ProviderUnavailable),
                    result = timeout(Duration::from_secs(180), work) => result.unwrap_or(Err(Failure::ProviderFailed)),
                }
            }).await;
            match result {
                Ok(Some(next)) => input = next,
                result => {
                    self.finish(id, result.err());
                    return;
                }
            }
        }
    }

    pub(super) async fn live_turn(&self, id: u64, mut input: TurnInput) {
        let mut first_turn = true;
        while let Some(next) = self.live_exchange(id, input, first_turn).await {
            input = TurnInput::Microphone(next);
            first_turn = false;
        }
    }

    async fn live_exchange(
        &self,
        id: u64,
        input: TurnInput,
        first_turn: bool,
    ) -> Option<mpsc::Receiver<Input>> {
        let (request, endpoint, session, settings, languages, mut instructions, gain, turn_number) = {
            let mut runtime = self.runtime();
            let turn = runtime.active.as_mut().filter(|t| t.id == id)?;
            let request = turn.voice_request.clone()?;
            let config = &turn.request.settings;
            let settings = config.assistant.realtime.clone()?;
            let mut prompt = config
                .languages
                .voice_instructions(&turn.request.system_prompt);
            if first_turn
                && matches!(
                    turn.report.source,
                    super::Source::Wake | super::Source::WakeTest
                )
            {
                let word = turn.wake_word.as_deref().unwrap_or("Гудвин");
                prompt.push_str(&format!(
                    " The wake word is {word}. Answer the request that follows it."
                ));
            }
            let result = (
                request,
                turn.live_endpoint.clone(),
                turn.live_session.take(),
                settings,
                config.languages,
                prompt,
                RecordingGain::new(config.transcription_gain, self.default_microphone_gain),
                runtime.voice_turn + 1,
            );
            runtime.voice_turn += 1;
            result
        };
        let tools = self.plugins.voice_tools(turn_number);
        if tools.definitions().len() > 0 {
            instructions.push('\n');
            instructions.push_str(TOOL_INSTRUCTIONS);
        }
        let work = async {
            let endpoint = endpoint.ok_or(Failure::ProviderUnavailable)?;
            let voice = session.is_none().then_some(settings.voice.as_str());
            let session = match session {
                Some(session) => session,
                None => endpoint
                    .connect(&settings.model)
                    .await
                    .map_err(Provider::failure)?,
            };
            session
                .configure(
                    voice,
                    &instructions,
                    languages.transcription.as_str(),
                    &tools,
                )
                .await
                .map_err(Provider::failure)?;
            let transcript = match &input {
                TurnInput::Text(text) => Some(text.clone()),
                _ => None,
            };
            session
                .submit(input, gain)
                .await
                .map_err(Provider::failure)?;
            let mut reply = Reply::new(&session, &tools, &request, transcript);
            let mut next = None;
            loop {
                if let Some(first) = reply.next_pcm().await.map_err(Provider::failure)? {
                    next = self.play_live_reply(id, first, &mut reply).await?;
                    if next.is_some() {
                        break;
                    }
                }
                if !reply
                    .continue_after_tools()
                    .await
                    .map_err(Provider::failure)?
                {
                    break;
                }
            }
            if next.is_none() {
                reply.finish_transcript().await.map_err(Provider::failure)?;
            }
            let mut runtime = self.runtime();
            let Some(turn) = runtime.active.as_mut().filter(|t| t.id == id) else {
                return Err(Failure::Cancelled);
            };
            request.check()?;
            if let Some(details) = turn.voice.as_mut() {
                details.transcript = reply.transcript.clone();
                details.answer = next.is_none().then(|| reply.answer.clone());
            }
            let answer = reply.answer;
            let transcript = reply.transcript;
            turn.live_session = Some(session);
            if let Some(text) = transcript.filter(|t| !t.trim().is_empty()) {
                runtime.push_message("user", text);
            }
            if next.is_none() && !answer.trim().is_empty() {
                runtime.push_message("assistant", answer);
            }
            Ok(next)
        };
        let result = request
            .step(async {
                timeout(Duration::from_secs(180), work)
                    .await
                    .unwrap_or(Err(Failure::ProviderFailed))
            })
            .await;
        if let Ok(Some(next)) = result {
            return Some(next);
        }
        let error = result.err();
        self.announce_voice_error(&request, error, languages.reply.as_str(), false)
            .await;
        self.finish(id, error);
        None
    }

    async fn play_live_reply(
        &self,
        id: u64,
        first: crate::wav::PcmAudio,
        reply: &mut Reply<'_>,
    ) -> Result<Option<mpsc::Receiver<Input>>, Failure> {
        let (next, played) = self.play_interruptible(id, first, reply).await?;
        if next.is_some() {
            timeout(Duration::from_secs(8), reply.interrupt(played))
                .await
                .map_err(|_| Failure::ProviderFailed)?
                .map_err(Provider::failure)?;
        }
        Ok(next)
    }

    async fn play_interruptible(
        &self,
        id: u64,
        first: crate::wav::PcmAudio,
        reply: &mut impl PcmStream,
    ) -> Result<(Option<mpsc::Receiver<Input>>, u64), Failure> {
        let monitor = Arc::new(PlaybackMonitor::default());
        let (started, mut onset) = oneshot::channel();
        {
            let mut runtime = self.runtime();
            let turn = runtime
                .active
                .as_mut()
                .filter(|t| t.id == id)
                .ok_or(Failure::Cancelled)?;
            if let Some(details) = &mut turn.voice {
                details.playback = Some(PlaybackMode::Streaming);
            }
            if turn.report.source != super::Source::Correction {
                turn.interruption = Some(Interruption {
                    monitor: monitor.clone(),
                    detector: Default::default(),
                    started,
                });
            }
            self.stage_locked(&mut runtime, id, Stage::Playing);
        }

        // Dropping the playback future kills aplay and discards its queued PCM.
        let mut next = None;
        let playback = tokio::select! {
            biased;
            Ok(rx) = &mut onset => { next = Some(rx); Ok(()) }
            result = self.player.play_stream(first, reply, &self.indicators, Some(&monitor)) => result,
        };
        {
            // Disarm under the same lock that accepts microphone speech. A frame
            // accepted as the speaker drains still owns the next turn.
            let mut runtime = self.runtime();
            if let Some(turn) = runtime.active.as_mut().filter(|t| t.id == id) {
                turn.interruption = None;
                if next.is_none() {
                    next = onset.try_recv().ok();
                }
            }
        }
        playback?;
        Ok((next, monitor.played_samples()))
    }
}
