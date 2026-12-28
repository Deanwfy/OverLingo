# Changelog

All notable changes to OverLingo are documented in this file.

## [1.5.0](https://github.com/Deanwfy/OverLingo/compare/v1.4.2...v1.5.0) - 2026-12-28

### Features

- Give the whole app a new look
- Translate offline on macOS 26 and later

### Bug Fixes

- Keep the webview's right-click menu to text fields and selected text
- Show a translation session whose connections all failed as paused, with stop and resume


## [1.4.2](https://github.com/Deanwfy/OverLingo/compare/v1.4.1...v1.4.2) - 2026-12-17

### Features

- Take the only translator that is ready when none is chosen
- Open and mark the setting that blocks a start
- Group translators by provider in the subtitle settings, and name providers by brand
- Show main window messages under the toolbar
- Use one keyboard focus ring for all controls
- Delete several history sessions at once
- Ask before clearing an API key or Workspace ID

### Bug Fixes

- Ask before deleting a history session
- Show each provider's own key format in the API key field

## [1.4.1](https://github.com/Deanwfy/OverLingo/compare/v1.4.0...v1.4.1) - 2026-12-16

### Bug Fixes

- Send the Soniox key as a bearer header
- Keep a silent Soniox session open
- Offer a translator only once it can actually start
- Show what is saved for a key and a workspace ID
- Keep the end of the last sentence when a session stops


## [1.4.0](https://github.com/Deanwfy/OverLingo/compare/v1.3.0...v1.4.0) - 2026-11-23

### Features

- Add Qwen3.8 LiveTranslate and widen the languages each model offers

### Bug Fixes

- Keep the unfinished subtitle when a session ends


## [1.3.0](https://github.com/Deanwfy/OverLingo/compare/v1.2.0...v1.3.0) - 2026-11-20

### Features

- Upgrade Soniox to its v6 real-time model

### Bug Fixes

- Offer Soniox only the languages it supports


## [1.2.0](https://github.com/Deanwfy/OverLingo/compare/v1.1.0...v1.2.0) - 2026-09-24

### Features

- Let older subtitles run off the top of the overlay
- Float the overlay's route labels over the subtitles
- Float the toolbar and settings above the subtitle box (#1)
- Make the subtitle size slider continuous and the text larger
- Keep the subtitle box where it was left
- Bring the subtitle box back at launch if it was showing at quit
- Check for and install updates from inside the app

### Bug Fixes

- Make selected segments and disabled route cards read correctly in dark mode
- Bring back the edit shortcuts on macOS
- Leave the translator unchosen until the user picks one
- Keep the audio source row where apps cannot be captured
- Show translator errors as sent and let a failed session be retried
- Start in the tray on Windows too

### Chore

- Stop uploading the macOS app archive
- Add the landing page and record the demo
- Name the publisher for Windows bundles
- Register the macOS login item through SMAppService
- Lay the overlay display settings out two by two
- Require macOS 14.5
- Fold the split overlay columns along a single hairline
- Call the overlay background slider opacity, not transparency
- Check out every text file with LF on all platforms
- Give the system audio route the accent and the microphone the green
- Let the translator and history pages grow with the window
- Round the subtitle window itself on macOS

## [1.1.0](https://github.com/Deanwfy/OverLingo/compare/v1.0.0...v1.1.0) - 2026-08-31

### Features

- Add a merged subtitle layout that interleaves both routes
- Choose which microphone to capture from

### Maintenance

- Sign macOS dev builds through a cargo runner
- Generate the changelog with git-cliff

## [1.0.0](https://github.com/Deanwfy/OverLingo/releases/tag/v1.0.0) - 2026-08-25

### Features

- Introduce OverLingo
