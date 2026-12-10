# SaranPod for NextUI

An iOS 27 / Liquid Glass style home screen and Navidrome music player for the
**TrimUI Brick** running [NextUI](https://github.com/LoveRetro/NextUI). Written in Rust
(SDL2 + tiny-skia), no web views, no Python on the device.

| Home | Widgets | Now Playing |
|---|---|---|
| ![Home](screenshots/home.jpg) | ![Widgets](screenshots/widgets.jpg) | ![Now Playing](screenshots/now-playing.jpg) |

Two paks that share one design kit:

- **SaranPod** (`SaranPod.pak`): the home screen. NextUI boots straight into it.
  - Home: menu, a big music card, and a glass dock of apps.
  - Widgets page (D-pad left): square and wide widgets such as calendar, battery, Wi-Fi,
    storage and system. Clocks are optional. Pin up to two to Home.
  - App Library (D-pad right): your paks in categories, with consoles under Games.
  - Control Centre (D-pad up): Wi-Fi and Bluetooth, music, brightness and volume sliders,
    the audio output, restart, power and sleep.
  - Now Playing in four styles (Classic, Cover, Glass, Minimal). Press SELECT to switch.
  - The D-pad moves freely: it jumps to the nearest item in the direction you press.
- **SaranPod Music** (`SaranPod Music.pak`): a Navidrome / Subsonic player.
  - Playlists, artists, albums, songs, recently added and favourites.
  - Music keeps playing in a small background service after you leave the app.
  - The home screen shows and controls whatever is playing.

## Build

You need Rust, [cargo-zigbuild](https://github.com/rust-cross/cargo-zigbuild) and an aarch64
`libSDL2-2.0.so.0` to link against (for example from Debian's arm64 `libsdl2-2.0-0` package),
symlinked as `build/linklib/libSDL2.so`.

```sh
RUSTFLAGS="-L $PWD/build/linklib" \
  cargo zigbuild --release --target aarch64-unknown-linux-gnu.2.28
cp target/aarch64-unknown-linux-gnu/release/saranpod-shell sd/Tools/tg5040/SaranPod.pak/
cp target/aarch64-unknown-linux-gnu/release/saranpod-music "sd/Tools/tg5040/SaranPod Music.pak/"
```

Then copy the contents of `sd/` to the root of the SD card.

### Fonts

The UI is designed for SF Pro, which can't be shipped here. Put `bold.otf`, `semibold.otf`
and `medium.otf` (any font works) in `res/fonts/` of both paks. The Noto fallback fonts in
`assets/fonts/fallback` (Thai, Lao, Khmer, Myanmar, Devanagari, Tamil, Telugu, Kannada) go in
`res/fonts/fallback/`. They are under the SIL Open Font License (`assets/fonts/fallback/OFL.txt`).

### Icons (optional)

SaranPod can use the Cuscon icon pack. It's a paid pack, so no icons are in this repo. If you own
it, unpack the APK and run:

```sh
cargo run -p saranpod-tools --release --bin cuscon -- icons /path/to/cuscon   # menu, dock, known paks
cargo run -p saranpod-tools --release --bin cuscon -- pack  /path/to/cuscon   # whole pack, matched by app name
```

Without it, apps use their own pak icons or a letter tile.

## Navidrome

Create `/mnt/SDCARD/.userdata/tg5040/SaranPod/navidrome.cfg`:

```
url=https://your.navidrome.server
username=you
password=your-password
quality=original
```

The password stays on the SD card. Requests use Subsonic's salted token auth, so the password
itself is never sent.

## Layout

| Folder | What |
|---|---|
| `ui/` | shared design kit: drawing, glass, fonts, status bar, Now Playing styles |
| `shell/` | the SaranPod home screen |
| `music/` | the music app and its background service |
| `tools/` | PC-side helpers (Cuscon icon import) |
| `sd/` | what goes on the SD card: paks and the boot hook |

## License

MIT, see `LICENSE`. The Noto fonts are under the SIL OFL 1.1.
