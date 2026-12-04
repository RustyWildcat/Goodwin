# Goodwin Station, home server and Companion

## Anti-pattern verdict

The sign-in, chat, timer and plugin walkthroughs exposed no deceptive interaction. This was an expert review of the OpenPencil frames against the running panel. Browser walkthroughs used controlled API responses to exercise errors, lost acknowledgements and recovery. The native profile review used Flutter widget tests. The two initial profile-storage loading frames use Flutter captures. Synchronous browser storage can finish before the first paint. The findings describe observed interaction paths and layout. Participant usability testing remains open.

## Coverage

| Surface | Evidence |
| --- | --- |
| OpenPencil | 936 functional frames on 38 product pages in a 59-page document. The library check changed a master at each component level in memory and verified propagation to its screen instances. |
| Browser panel | 934 state and viewport pairs have a screenshot of the running panel. Walkthroughs exercised Station and server routes, the six bundled plugin interfaces, and ESP32-specific controls. |
| Companion | Android and iOS use the selected host’s panel. Fifty-eight Flutter captures cover profile management. The Android 15 gallery contains 474 in-app captures and two handoffs to Chrome at 280 and 390 logical pixels. Together with the Flutter captures these cover all 534 mobile frames, including settings, bundled plugins, ESP32, rooms and invitations. Most states use controlled API responses in the production WebView. The live enrollment walkthrough used compiled Station and home-server processes, separate data directories and a debug APK with the test CA scoped to loopback. |
| System interactions | The browser walkthroughs cover 18 focus and text-entry examples and two external-browser returns. On an Android 15 emulator, the Companion profile editor accepted an address with the system keyboard. In the embedded panel, a timer entered with the keyboard at both 280 and 390 logical pixels reached the installed Goodwin timer plugin. Cancelling Android’s document picker returned to Plugins. Opening the saved profile in the browser reached Chrome’s first-run screen, and Android Back restored the profile. Physical devices and iOS WebKit remain unverified. |

Every functional frame has a corresponding runtime capture. Each pair identifies a route and state for visual review. The presence of a capture alone does not establish visual equivalence. Device names, readings, installed packages, timestamps and message history come from the test endpoint.

## Priority issues

### Major · Stopping a voice request depended on finding a header action

The recording and playback frames place Stop beside the current voice stage. The panel put it in the header, away from the microphone status. Both clients now show one Stop action in the page for a cancellable voice request. If another task occupies the Station, Start stays disabled. After a successful request the page shows the transcript and reply. A failed stage offers diagnostics and retry. The full report remains in its disclosure.

At 280 and 390 logical pixels, Chrome and the Android WebView posted the current recording or playback ID, displayed the first simulated failure, and retried with the same ID. The 22 mobile voice frames in OpenPencil now highlight the speaker tab used by this route. [Voice request](../../../web/src/pages/station/VoiceRequestPage.tsx)

### Major · Changed settings concealed the reason a voice test failed

After a configuration change the last test only asked the owner to run it again. The Diagnostics page now keeps the recorded failure, its stage and the recovery link beside the warning. On phones the failed request precedes the journal and system metrics. On desktop the last request and test actions share a card beside the resource readings and installed version. A missing measurement leaves the duration empty. A recorded zero remains visible. Sixteen browser cases covered a completed request, an earlier failed test, a measured zero and an empty report at all four widths. [Voice report](../../../web/src/pages/settings/components/VoiceCheck.tsx)

The Android 15 walkthrough opened the diagnostic export from the running local Station. The system share sheet showed `goodwin-diagnostics.json`. Its cached file parsed as JSON and contained the same counter names as the Station endpoint. Cancelling returned to Diagnostics.

### Major · A browser profile could lose its speaker after an address change

A profile created from discovery has a stable speaker ID. The browser now looks for that ID when opening the speaker controls and uses the address and port in the current discovery response. If the search fails, the owner can retry or open the saved hostname directly. Changing the selected profile during the search discards the old result. A browser walkthrough at 280 and 390 pixels moved the endpoint and verified that the saved name and address stayed intact. [Connection profiles](../../../web/src/pages/profiles/ProfilesPage.tsx)

### Minor · The connection status wrapped inside the Android WebView

The short “Online” label on the speaker page occupied two lines despite enough room beside it. The Android System WebView (124.0.6367.219) reserved too little space for the status marker. The shared status component now sets the marker’s inline size explicitly. The rebuilt panel displayed the status on one line at 280 and 390 logical pixels in Companion on Android 15. [Status component](../../../web/src/components/ui-kit/Feedback.css)

The same walkthrough found that the native loading indicator could shrink the WebView to four logical pixels during navigation. The indicator now overlays the panel, and the app keeps the shared header between pages. Both phone widths retained all 720 logical pixels of content height while the next page’s script was delayed.

### Minor · The phone package catalog showed a detail screen

The phone frames labelled “Installed” showed a single package’s version, settings and deletion controls. The running catalog lets users open an installed plugin from its row and expand that row’s actions. The revised phone examples place the archive action above the list. The disabled example expands the selected plugin and shows the enable and delete buttons together. The catalog also uses the public compact switch for per-plugin VPN routing. The Android walkthrough verified its 44-pixel track, 48-pixel touch target, accessible name and update request at both widths. [Plugin catalog](../../../web/src/pages/plugins/PluginsPage.tsx)

### Major · Changing a speaker password required turning protection off

**Heuristic: error prevention.** The protected-access layout offered Change password. The panel only offered to turn password access off and set it up again. That sequence would leave the panel open to other clients during the change. The new form updates the password while protection stays on, renews the initiating session, and invalidates the old sessions. A browser walkthrough against the compiled Goodwin service confirmed that the success message survived session renewal, the old password was rejected, and signing in with the new password returned the owner to the requested chat. The ESP32 emulator also exercised password rotation. [Access controls](../../../web/src/pages/settings/components/PanelAccessControls.tsx)

### Major · A failed plugin download left the page unusable

**Heuristic: help users recover from errors.** A user opening an installed plugin could see an error with no second attempt. This broke recovery from a temporary connection failure. Both the plugin page and its dashboard card now announce loading and offer Retry after an import or render failure. The selected plugin and language are retained. A browser walkthrough rejected the first module request and then loaded Weather from the same screen. [Plugin page](../../../web/src/pages/plugins/ExtensionPage.tsx)

### Major · Passing an invitation to a known speaker required manual copying

**Heuristic: recognition rather than recall.** From a home room, a browser user had to remember the speaker address and copy two values into a second panel. The server now offers the saved speaker profiles. Selecting one opens its pairing form, carries the invitation and certificate, and lets the owner confirm trust on the speaker. Companion opens its local profile chooser from the same action. Both clients retain the copy option. A two-origin browser test confirmed the certificate reached the selected speaker and that pairing started only after the owner confirmed.

After selecting a speaker in Companion, the server page used to keep showing the issued token when the owner returned. It now shows the transfer receipt, the speaker-pairing action and a way to reopen the invitation details. The Android test created a home and a room over HTTPS, opened the native speaker picker and signed in to the local Station. The owner selected the supplied certificate and confirmed trust. The Station API subsequently reported an online connection. [Invitation receipt](../../../web/src/pages/server/InvitationTransfer.tsx)

Cancelling the picker or closing sign-in before the receiving speaker displayed the invitation left the sender on its original form. The completed handoff focused its receipt and hid the one-time token. Invitation details reopened the original information. The same Android walkthrough found that the native password field exposed most of the form as its accessibility bounds. Grouping the field’s semantics reduced its focus area to the 50-logical-pixel input and the test entered the password by targeting that element.

### Major · A timer could lose its acknowledgement

**Heuristic: help users recognise and recover from errors.** When a home timer request lost its response, the panel reported that the timer plugin was unreachable. The owner could not tell whether the server had created the timer. The form now reports the missing acknowledgement and keeps the original duration, name and destination. Retrying the same request reuses the operation identifier so the server can return the first result. On four viewport sizes, two submissions after a simulated lost response sent the same identifier. [Home timers](../../../web/src/pages/server/ServerHomes.tsx) · [Timer form](../../../plugins/timers/ui/index.tsx)

The home timer form now keeps the speaker, signal room, minutes, seconds and name together. Its submit action displays Retry immediately below an unconfirmed response. The form keeps the destination and inputs locked while the server is processing the request. An accepted retry clears the submitted name and shows a confirmation. Chrome tested all four widths, and Companion tested both phone widths. Each retry carried the same operation ID and payload. The fourteen mobile home timer frames now use the same fields, including the draft and feedback during recovery.

The timer-list failure state offered Retry in OpenPencil. The plugin previously waited for its next automatic poll. Retry now reads the list immediately, keeping the draft and the last known timers visible. In the Android WebView, retrying after a simulated failure issued one read and restored the list in under 300 ms at both phone widths. Six mobile frames now show the separate minute and second inputs already supported by the plugin.

### Minor · The navigation marker pointed to the speaker while editing sound

**Heuristic: consistency and standards.** A mobile user entering Sound from Settings saw Speaker selected in the bottom bar. The marker now follows Menu for settings and Speaker for a voice request. This restores agreement between the destination and its navigation context. [Navigation](../../../web/src/components/PanelLayout.tsx)

The mobile Station menu was drawn as a standalone page. In the panel, Menu opens a bottom sheet above the current route. Both phone frames now show the sheet, current settings destination, saved profiles, access preferences and example pinned plugins. At each width, Android Back dismissed the sheet, kept the settings route and returned focus to Menu.

### Minor · Reading an older message concealed new replies

**Heuristic: visibility of system status.** A user following an earlier exchange needed a way to find an incoming reply without losing their reading position. Both the shared conversation and the four OpenPencil widths now offer an explicit jump to the latest messages. The browser check includes a failed submission and retry while preserving the draft. [Conversation](../../../web/src/pages/now/components/Conversation.tsx)

### Minor · Some settings drafts had no local way to cancel

**Heuristic: user control and freedom.** Changing a field left a pending draft until the user saved it or attempted to leave the page. The shared save row now offers Cancel while the form is dirty. In the sound walkthrough Cancel restored the saved volume without writing to the device. [Save actions](../../../web/src/components/ui-kit/SaveActions.tsx)

### Minor · The polling chat concealed a reply until it finished

**Heuristic: visibility of system status.** While a speaker prepared a reply, the browser could show a live draft over the event stream. On a polling connection, the same draft stayed invisible until the final message arrived. Both transports now apply the draft in the state snapshot. A browser walkthrough showed the partial reply, received the final text, and counted one assistant message at each of the four widths. The history also shows connection progress before its first snapshot. [Panel state](../../../web/src/helpers/panel.ts)

### Minor · An unsupported speaker offered package installation

**Heuristic: error prevention.** Opening the direct Plugins URL on a build without package support offered an upload that the speaker could never accept. The page now explains the device capability before offering any actions. The capability comes from the running speaker, so ESP32 builds with plugin support keep their catalog. [Package catalog](../../../web/src/pages/plugins/PluginsPage.tsx)

### Minor · Losing a session looked like an ordinary sign-in

**Heuristic: visibility of system status.** A user whose panel session ended mid-task saw the regular password form with no explanation. The panel now identifies an expired session and keeps the requested destination. A first-time owner also sees confirmation that password setup succeeded before continuing to the controls. [Sign-in](../../../web/src/pages/login/LoginPage.tsx)

### Minor · Switching clients moved the conversation controls

**Heuristic: consistency and standards.** Opening the same chat at the same width moved the back, profile and conversation controls in Companion. Both clients now use the same header layout. The sign-in page also identifies its shared header, so Companion can omit its extra toolbar. A four-width browser check compared the positions and sizes of headings, links, status text and buttons before and after enabling the Companion bridge.

### Minor · Submitting an action looked like losing access to it

The public plugin button used its unavailable colors when a request was in progress. The panel and plugin now keep the action color and show a progress indicator while preventing a second submission. A browser check compared five variants in six states against the OpenPencil masters in both implementations. It checked the fill, outline, text color, type metrics, control height and the focus and busy indicators. The two switch densities also match their masters in both positions and retain a 48-pixel touch target. [Buttons](../../../web/src/components/ui-kit/Button.css) · [Switches](../../../web/src/components/ui-kit/Fields.css)

### Minor · The volume slider used the browser’s native track dimensions

On the phone sound screen the slider and its surrounding card pushed the test tone action below the position in the design. The phone card now uses the compact spacing and the shared slider draws a four-pixel track and an 18-pixel thumb. Its native range input retains a 48-pixel touch target on phones. The displayed value and the accessible value use the selected language’s percentage format.

Chrome and Android WebView walkthroughs exercised 0%, 45% and 100%, keyboard adjustment, cancelling a draft, and a plugin form with a fractional range step. The Android gallery includes all 14 mobile sound frames. [Volume form](../../../web/src/pages/settings/components/SpeakerVolumeForm.tsx) · [Range styling](../../../web/src/components/ui-kit/Atoms.css)

### Minor · Profile fields moved their labels between clients

The native profile editor put labels inside the field border. The form now keeps the name and address labels above their fields, as in the mobile template. Tapping the label focuses the input. Submitting a missing name or invalid endpoint returns focus to the affected field. Both cases were exercised in Flutter at 280 and 390 logical pixels.

### Minor · The selected profile was hard to distinguish at phone widths

The browser showed the same outline on both saved profiles. At 280 px the add action wrapped beside the section heading. The selected profile now has the green outline and check from the mobile template. The list shows the short add label, and its accessible name still identifies a profile. Both clients give the address the full width under the name and reserve a separate touch target for the actions menu. Companion bundles IBM Plex Mono for the addresses. Browser and Flutter walkthroughs exercised selection, editing and return at both phone widths.

### Minor · Moving between room actions hid the selected destination

On a desktop-sized screen, opening a room or its invitation removed the home and room selectors. The home server now keeps the selectors and the links to speakers, invitations, timers and home chat visible across these views. The Station settings directory also follows the layout for its current width. Wide screens group voice, speaker and maintenance controls, while phone screens use a list of destinations. [Home server](../../../web/src/pages/server/ServerHomes.tsx) · [Settings directory](../../../web/src/pages/settings/SettingsPage.tsx)

The home-server mobile templates had an empty navigation slot even though both clients keep Homes and Menu at the bottom of the viewport. All 58 mobile home, room, invitation, timer and chat frames now use the linked home-server navigation organism for their width. In keyboard states the bar follows the shortened viewport.

In the assistant settings, the engine and its recognition, chat and speech stages now precede the links to language settings, provider connections and the setup wizard. When a provider is missing, its recovery action stays above the form.

### Minor · The desktop dashboard omitted the working chat composer

The desktop frames showed a recent exchange and links to the full chat and speaker controls. The running panel also allows an immediate reply. An earlier panel change fixed the mini chat height so incoming messages scroll inside it. All eight desktop dashboard frames now have a 448-pixel conversation card, a linked history component and a composer with a disabled send button for an empty draft. The panel retains the fixed-height chat and exposes both destinations below it. [Dashboard conversation](../../../web/src/pages/now/MiniChat.tsx) · [OpenPencil library](<Goodwin Design System.fig>)

### Minor · Detailed weather readings obscured the next dashboard section

The phone card repeated the wind, apparent temperature, timestamp and timezone from the forecast page. Those readings pushed the conversation down the dashboard. The compact card now shows location, temperature and condition together with refresh and attribution. Timers show the remaining time in the shared monospace role, and Spotify labels playback while keeping transport controls available. Each card has one visible link to its plugin page at each width. Browser walkthroughs followed all three links and exercised timer extension, playback pause and weather refresh at 280, 390, 720 and 1440 pixels. [Dashboard cards](../../../web/src/pages/now/PluginCard.tsx) · [Weather views](../../../plugins/weather/ui/index.tsx)

The full forecast now groups the city and each forecast day on phones. A reader can expand the observation details and find the wind, apparent temperature and local timestamp. If a refresh fails after a successful reading, the panel labels the last known data with its observation time. City configuration errors clear readings from the previous location. [Weather page](../../../plugins/weather/ui/index.tsx)

A separate walkthrough installed the Timers, Weather and Spotify release binaries and web modules through the running local Goodwin panel. It created a three-minute timer in the plugin, extended it from the dashboard and verified that its stored deadline moved by 60 seconds. It also followed the missing-city action into Weather settings and opened the installed Spotify player. Streaming music and a live weather provider were outside this walkthrough.

## Positive findings

- The original dashboard frames omitted playback commands, while the shipped Spotify card let listeners pause or resume a track. The revised desktop and phone examples link the cover, playback button and command glyph to the library. All four full-player buffering examples retain Pause. The host command list determines whether the button is enabled. The player also keeps the queue, history, artwork, elapsed time and pending-command feedback in the shared light layout. [Playback controls](../../../plugins/spotify/ui/PlaybackControls.tsx) · [Player](../../../plugins/spotify/ui/index.tsx)

- Station owners can set a password or explicitly choose open access during first run. On a rejected password, the form retains the value, identifies the field and returns focus. The server keeps its own owner-access rules. [Web sign-in](../../../web/src/components/PanelPasswordForm.tsx)
- The desktop and mobile examples for each task share one OpenPencil page. All four Station chat widths include a reader looking at earlier messages with a new response below. The jump action leaves control of scrolling with the reader. [Screen library](<Goodwin Design System.fig>) · [Station conversation](../../../web/src/pages/now/components/Conversation.tsx)
- Both clients keep a home's failed draft available for retry. The user's message and the assistant's reply have visible author labels, and switching homes clears the previous home's exchange. [Home chat](../../../web/src/pages/server/HomeChat.tsx)
- Destructive panel confirmations identify the consequence and focus Cancel. Chat guidance reflects provider and wake-word readiness. [Confirmation](../../../web/src/components/ui-kit/ConfirmDialog.tsx) · [Empty chat](../../../web/src/pages/now/components/EmptyConversation.tsx)
- The selected home has direct chat and timer destinations. Returning to the home keeps its selection. The home composer describes how long the last exchange stays visible. [Home directory](../../../web/src/pages/server/ServerHomes.tsx)
- Native profile tools can reuse the selected endpoint's panel session. For a discovered speaker, a user can resolve its saved identity after a Wi-Fi change and reopen network settings at the new address.
- Companion uses the shared panel header when the panel provides one. The profile menu retains access to native tools and network discovery. Older panels keep the native toolbar.
- A browser can save both profile types, restore the selection, edit the address and cancel deletion. LAN discovery queries the network of the selected Station or server. Room and invitation links restore the selected destination after a refresh.
- At phone widths the system-event filter lives in conversation options. The clear-history action keeps the first row and the scrollable thread occupies the remaining space above the composer.

## Open finding

**First-run provider installation.** At 390 px the OpenPencil frame sends the owner to Plugins. The current wizard offers the provider package download and a local file picker in the same step. The app opens the same wizard. The editable template still needs to show the download and file-selection actions that were exercised in the wizard. [Setup page](../../../web/src/pages/setup/SetupPage.tsx)
