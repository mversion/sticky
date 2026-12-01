# Sticky for Android

The phone side of Sticky: the same items, notes and folders as the Windows app, synced through
the Sticky server (`sticky.mversion.com`), with reminders as notifications.

- **Sign in** with Google (Credential Manager). The server checks the ID token with Google.
- **Add** by typing the Sticky way ("remind me to call Bob at 4pm #later"). The server runs the
  Windows app's own parser, so it means the same everywhere; offline, the text is added as is.
- **Tick, edit, pin, set a time, delete.** A repeating item ticked off moves on to its next time
  (worked out by the server).
- **Reminders** are exact alarms that pop up a notification with Done and Snooze 10 min, and come
  back after a restart.
- **Sync:** every 30 seconds while the app is open, soon after a change on the phone, and every
  15 minutes in the background. Items are kept as the same JSON as `items.json` on Windows, so
  fields the phone doesn't edit (steps, tags, repeat) survive untouched.
- **Updates:** the app checks `/app/android/latest.json` on the server and offers the new APK.

## Build

Needs JDK 17 (`%LOCALAPPDATA%\Programs\jdk-17`) and the Android SDK (platform 35, build-tools
35.0.0).

```powershell
$env:JAVA_HOME = "$env:LOCALAPPDATA\Programs\jdk-17"
$env:JAVA_TOOL_OPTIONS = '-Djdk.net.unixdomain.tmpdir=C:\no-such-dir-uds'   # this PC's Java loopback quirk
.\gradlew.bat assembleRelease
```

The signing key is outside the repo: `~/.android-keys/sticky-release.jks` with its passwords in
`~/.android-keys/sticky-keystore.properties`. Google sign-in is tied to this key's SHA-1, so keep
it safe. Debug builds use it too.

## Publish

Bump `versionCode` and `versionName` in `app/build.gradle.kts`, build, then from the repo root:

```bash
server/deploy.sh --apk android/app/build/outputs/apk/release/app-release.apk <versionCode> <versionName>
```
