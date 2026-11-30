//! Shared guest-side support for streaming voice provider packages.
#[cfg(any(target_arch = "wasm32", test))]
mod audio;
#[cfg(target_arch = "wasm32")]
pub mod compatible;

#[cfg(target_arch = "wasm32")]
pub mod guest {
    use goodwin_error::Result;
    use goodwin_plugin::{
        Plugin,
        realtime::{Event, Request},
    };
    use serde_json::{Value, json};

    pub trait RealtimeProvider: Default {
        fn handle(&mut self, request: Request) -> Result<Event>;
    }

    #[derive(Default)]
    pub struct Live<P>(P);
    impl<P: RealtimeProvider> Plugin for Live<P> {
        fn registration(&self) -> Value {
            json!({"apiVersion": 1})
        }
        fn supports_realtime(&self) -> bool {
            true
        }
        fn realtime(&mut self, request: Request) -> Result<Event> {
            self.0.handle(request)
        }
    }
    pub fn open<P: RealtimeProvider>() -> Result<Live<P>> {
        Ok(Live::default())
    }
}
