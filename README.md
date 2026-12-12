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
`assets/fonts/fallback` (Thai, Lao, Khmer, Myanmar, Devanagari, Tamil, Telugu, Kannada, and Noto Emoji as `emoji-regular.ttf`) go in
`res/fonts/fallback/`. They are under the SIL Open Font License (`assets/fonts/fallback/OFL.txt`).

Other families for Settings → Appearance → Font go in their own folder, `res/fonts/<key>/` with
`bold`, `semibold` and `medium` (`.otf` or `.ttf`); the keys are listed in `FONT_FAMILIES` (`ui/src/gfx.rs`).
All of them are free Google Fonts under the SIL Open Font License; the ten added from the Fontleroy pak's
set (Atkinson Hyperlegible, Cabin, Exo 2, Varela Round, Rajdhani, Orbitron, JetBrains Mono, Space Mono,
Pixelify Sans, Press Start 2P) are the static weights from Google Fonts, with each `OFL.txt` alongside. Balsamiq Sans has only Regular and Bold, so Regular is its `medium` and Bold its `semibold` and `bold`. `boombrick/` is a pair, like Boombrick: Outfit for `bold` and `semibold` (headings), Figtree for `medium` (body text), with both OFL files.

### Icons (optional)

SaranPod can use the Cuscon icon pack. It's a paid pack, so no icons are in this repo. If you own
it, unpack the APK and run:

```sh
cargo run -p saranpod-tools --release --bin cuscon -- icons /path/to/cuscon   # menu, dock, known paks
cargo run -p saranpod-tools --release --bin cuscon -- pack  /path/to/cuscon   # whole pack, matched by app name
```

Without it, apps use their own pak icons or a letter tile.

Which icon an app gets is decided by its pak folder name, so an app keeps its icon when it is
deleted and installed again. The order is: `res/icons/app/<name>.png`, then the hand-picked list in
`res/app-icons.txt` (`App name = cuscon_icon`, or a `.png` path; it covers the Pak Store's tool
paks), then a pack icon with exactly the app's name, then the pak's own icon, then a word match.
To change an icon, edit that list.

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

## Pop-up apps

Some widgets are small apps: press A on the tile to open them over the current screen.

| App | What it does |
|---|---|
| Claude | Shows your Claude plan usage (5-hour and weekly), and lets you **allow or deny** Claude Code's permission prompts from the Brick. |
| Speed Test | Measures download, upload and ping (Cloudflare), plus optional home-network speed. |
| LAN Devices | Lists the devices on your Wi-Fi, with names from your DNS (e.g. Pi-hole). |
| Memos | Shows recent notes from a [Memos](https://usememos.com) server. X posts what's playing. |
| TV Remote | Controls an Android TV over ADB (network debugging on). The Brick's buttons become the remote. |

They read `/mnt/SDCARD/.userdata/tg5040/SaranPod/apps.cfg` (keep it private):

```
memos_url=https://memos.example.com
memos_token=your-memos-access-token
tv=192.168.1.50:5555
bridge=http://your-pc.lan:8787
bridge_key=output-of-saranpod-bridge-key
speed_lan=http://your-server:3010/downloading   # optional
```

### Claude bridge (on your PC)

`saranpod-bridge` runs next to Claude Code and serves the Brick:

```sh
cargo install --path tools --bin saranpod-bridge   # or copy target/release/saranpod-bridge
saranpod-bridge key                                # put this in apps.cfg as bridge_key
saranpod-bridge serve                              # run it as a user service
```

Then in `~/.claude/settings.json` add a `PermissionRequest` command hook running
`saranpod-bridge hook`, and a `statusLine` command running `saranpod-bridge statusline` (that's
how the plan usage reaches it). On the Brick, open Claude and press Y ("Answer here").

The hook never allows anything by itself. If the bridge isn't running, the Brick isn't
answering, or nobody answers in 90 seconds, Claude Code shows its normal prompt.

## Saran — the OS (Brick, internal memory)

Saran is the operating system; SaranPod is the device and its home screen.

The Brick can run SaranPod as its whole system: **kernel -> stock firmware services -> SaranPod**.
No NextUI and no stock menu run, and every program on top of the stock firmware is this repo's Rust:

| Program | Does |
|---|---|
| `saranpod-shell`, `saranpod-music` | home screen, Music |
| `saranpod-sysd` (`sysd/`) | volume keys (MENU + volume = brightness, SELECT + volume = colour temperature), side mute switch, headphone jack, audio output (speaker / headphones / Bluetooth / USB DAC), CPU policy, LEDs, Wi-Fi and Bluetooth start-up, power off and restart |
| `saranpod-sshd` (`sshd/`) | SSH: public-key login, commands, terminal, SFTP/scp (built on [russh](https://github.com/Eugeny/russh)); turned on and off in Settings → Sharing → Remote Login (`/usr/saranpod/data/ssh-off`) |
| `saranpod-paks` (`paks/`) | runs NextUI/MinUI pak apps from Apps, drawn in Saran's style without changing the paks (see below) |
| `saranpod-hw` (`hw/`) | shared library: settings file, volume, backlight, display colour and calibration |

`saranpod-sysd status | vol <0-20> | bright <0-10> | cpu <mode> | wifi on/off | bt on/off | poweroff | reboot`
also work from a shell. Settings live in `/usr/saranpod/data/hw.cfg`.

Install: put the binaries in `/usr/saranpod/bin/`, the two paks and `data/` in `/usr/saranpod/`,
fonts and the icon pack in `/mnt/UDISK/saranpod/{fonts,cuscon}` (linked from each pak's `res/`),
`internal/boot.sh` and `internal/home.sh` in `/usr/saranpod/`, and `internal/runtrimui.sh` as
`/usr/trimui/bin/runtrimui.sh` (keep the old one). `boot.sh` bind-mounts the internal folders over
their SD card paths, so the programs' paths don't change. Apps can live on internal memory too:
a pak in `/mnt/UDISK/Apps/<name>.pak` is bind-mounted at `Tools/tg5040/<name>.pak` at boot.

Safety: a file named `saranpod-off` on the SD card makes the Brick start the old way; if
`saranpod-sshd` isn't listening within 3 s, dropbear from the SD card is started instead; ADB (stock)
always starts first.

### Pak apps in Saran's style

Many paks are shell scripts that draw nothing themselves: they call shared helper programs.
`saranpod-paks` answers to those names with the same options and exit codes, and draws in Saran's
design (glass cards, iOS switches, accent colour, chosen font):

| Helper | Shown as |
|---|---|
| `minui-list` | a Settings-style glass list; true/false options become switches, other options `‹ value ›` |
| `minui-presenter` | a glass message card, or a full-screen picture; several items page with left/right |
| `minui-keyboard` | a glass keyboard (L1 shift, R1 symbols, START done, Y cancel) |
| `show2.elf` | NextUI's loading screen: a glass card with a progress bar (`/tmp/show2.fifo`: `TEXT:`, `PROGRESS:`, `QUIT`) |
| `say` | a one-line message |
| `minui-power-control` | nothing (saranpod-sysd already handles the power button) |

Paks get the same environment NextUI gives them (`DEVICE=brick`, `SYSTEM_PATH`, `SHARED_USERDATA_PATH`,
`ROMS_PATH`, …). Apps hides NextUI's own system paks and paks Saran replaces (Settings, Battery, Clock,
Updater, SSH Server, Fontleroy, …, see `HIDDEN` in `shell/src/main.rs`); they stay on the SD card for NextUI.

SaranPod starts every pak as `saranpod-paks run '<pak>/launch.sh'`. That bind-mounts the helper over
every copy the pak bundles (any platform folder, also names like `minui-list-tg5040`) and over NextUI's
`.system/tg5040/bin/show2.elf`, puts the helper names first on `PATH`, runs the pak, and removes the
mounts afterwards. Nothing on the SD card changes, so paks installed or updated later work the same way.
Paks with their own compiled screens (NextCommander, Pak Store, …) run unchanged in their own look.

After a pak exits, `saranpod-paks run` also runs `saranpod-sysd restore` (CPU, LEDs, volume, brightness
and colour back to Saran's settings) and remembers anything the pak left running in `/tmp/saranpod-bg`
(UIPod's background player, for example). When Music starts playing it stops those first, so two apps
never play at once. `saranpod-paks background` lists them; `saranpod-paks stop-background [name]` stops them.

## Layout

| Folder | What |
|---|---|
| `ui/` | shared design kit: drawing, glass, fonts, status bar, Now Playing styles |
| `shell/` | the SaranPod home screen |
| `music/` | the music app and its background service |
| `paks/` | `saranpod-paks`: pak helpers in Saran's style |
| `tools/` | PC-side helpers: Cuscon icon import, `saranpod-bridge` |
| `sd/` | what goes on the SD card: paks and the boot hook |

## License

MIT, see `LICENSE`. The Noto fonts are under the SIL OFL 1.1.
