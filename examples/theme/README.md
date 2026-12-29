# Custom Theme Folder

Drop optional artwork files into a `theme/` directory beside `SaveDock.exe` (or any path configured under `theme.dir` in `savedock.json`):

- `hero.png` (recommended `1920x620` or 16:9 panoramic PNG/JPG) — top cinematic banner with subtle Ken Burns parallax. If omitted, SaveDock renders a built-in procedural twilight horizon using your configured palette.
- `logo.png` (transparent PNG) — rendered over the left side of the hero banner. If omitted, SaveDock renders a crisp typographic title banner using `app.title`.
- `icon.ico` (multi-resolution `.ico`) — applied at runtime to the window and Windows taskbar. If omitted, SaveDock uses its built-in geometric icon.

All colors (`bg`, `surface`, `accent_primary`, `accent_secondary`, `accent_tertiary`, `accent_success`, etc.) can also be customized in `savedock.json` under `theme.palette`.
