# Memory

Install `memory-wasm32.tar.gz` in **Plugins** and use a model that supports function calls. The model chooses when to save durable facts from ordinary conversation and when a personal detail would help answer a question. Routine use needs no special phrase or system prompt.

“I usually drink espresso” belongs to the user profile. “Goodwin, you run a YouTube channel” belongs to the assistant profile. Later, “What are you working on?” can recall the channel. “How long do I boil eggs?” can go directly to the answer. Keep details you want recalled selectively out of the always-present system prompt.

Each profile has 64 slots. Each fact has a stable key, a short statement in the speaker's language and English search terms supplied by the model. Lookup ranks matching words in the key, terms and statement and returns up to four facts. Corrections replace the fact at the same key. Ask “What do you remember about me?” to review a profile or “Forget my coffee preference” to delete a fact.

Open **Plugins → Memory** and choose **About me** or **About Goodwin** to see the entire profile. Use **Add fact**, **Edit** or **Delete** to manage a record. Search words are optional for manual entries. Voice and chat can use a saved edit immediately. If a record changes while the editor is open, the page shows the current version before applying your correction. Uploading the updated package keeps facts saved by earlier versions.

The plugin keeps both profiles in its local data directory in `facts.json`. Everyone using the same Goodwin installation shares the user profile. The assistant provider receives facts returned by lookups. Disabling the plugin preserves its data. Older hosts with WASM storage and voice tools can use it in voice conversations. Panel chat requires a host with `chatTools` support.
