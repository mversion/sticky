# Sticky sync server

Signs you in with Google and keeps each account's items and folders in step across its
devices: Sticky on Windows and the Android app.

- One record per item (plus one for the folder list), keyed by a unique id. The newest change
  wins; deletes are kept as markers so other devices drop the item too.
- Each accepted change gets the account's next sequence number. A device sends its own changes
  and the last number it saw, and gets back everything newer.
- Home alerts (printer, doorbell, Home Assistant, chat) aren't synced: they belong to the PC
  that showed them.

## Settings (environment)

| Name | What |
|---|---|
| `STICKY_ALLOWED_EMAILS` | Comma separated Google accounts that may sign in. Each has its own tasks. |
| `STICKY_GOOGLE_WEB_CLIENT_ID` | Audience of the Android app's ID tokens. |
| `STICKY_GOOGLE_DESKTOP_CLIENT_ID` / `_SECRET` | The Windows app's Google client. The secret stays on the server: the app sends its one-time code and the server swaps it. |
| `STICKY_DATA` | Folder for `sticky.db` (default `/data`). |
| `STICKY_PORT` | Default 8096. |
| `STICKY_DEV_LOGIN` | `1` allows sign-in with just an allowed email. For local testing only. |

## API

- `GET /api/auth/config`: the public client IDs.
- `POST /api/auth/desktop` `{code, code_verifier, redirect_uri, device}` → `{token, email}`
- `POST /api/auth/idtoken` `{id_token, device}` → `{token, email}`
- `POST /api/auth/signout`, `GET /api/me` (Bearer token)
- `POST /api/sync` `{since, changes: [{uid, kind, updated, deleted, data}]}` →
  `{seq, changes: [...]}`. `updated` is milliseconds since 1970.

## Deploy

On the Docker host: copy this folder, `docker build -t sticky-server:latest .`, then run it with
a `/data` volume and the settings above in an env file.
