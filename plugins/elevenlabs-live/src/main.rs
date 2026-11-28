use goodwin_gpt_live::{RealtimeApi, run};

fn main() -> goodwin_error::Result<()> {
    run(RealtimeApi::ElevenLabs)
}
