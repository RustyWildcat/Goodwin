# YouTube playback

The YouTube WASM plugin searches InnerTube by title and artist or accepts a direct YouTube video link. The Linux Goodwin host decodes the audio and plays it on the speaker's Music layer. Speech and notifications stay audible over music.

1. Build Goodwin for Linux with `wasm-plugins` and update the speaker to that build. Run `bash scripts/build-wasm-plugins.sh --package-dir target/plugins` and upload `target/plugins/youtube-wasm32.tar.gz` under **Plugins**.
2. The plugin can try public tracks anonymously. To use a YouTube account, open **YouTube → Settings** and save the value of the `Cookie` header from your own signed-in `www.youtube.com` session, including its `SAPISID` cookie. Treat the cookie as an account credential. The Goodwin host stores it as a plugin secret and sends it only to the YouTube API endpoint. Revoke or replace it when the session expires.
3. Use a tool-capable assistant and say “Гудвин, включи на YouTube песню «Группа крови» группы «Кино»”. The same commands work in panel chat. Ask YouTube to pause, resume, stop or report its status. The plugin selects the first video result and accepts direct links from `youtube.com`, `music.youtube.com` and `youtu.be`.

The plugin needs a direct WebM/Opus stream in the InnerTube response. It reports a playback error when YouTube requires a format, signature or sign-in flow it does not support. Google sign-in takes place in the browser. The plugin does not present its own sign-in screen. YouTube limits automated access and can reject a request independently of Goodwin. [YouTube Terms of Service](https://www.youtube.com/t/terms)
