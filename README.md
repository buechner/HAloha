![HAloha](assets/banner.svg)

# HAloha 🌺

**HA** + **aloha**: a small native viewer for Home Assistant dashboards, written in
Rust with [Slint](https://slint.dev). It needs no browser. It shows and controls the
dashboards you already have; editing them stays in Home Assistant.

Say aloha to your home from the tablet on the wall or the Raspberry Pi in the drawer.
HAloha travels light: *wikiwiki* (quick) to respond, and easy on memory.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/home-light.png">
  <img src="docs/home-dark.png" alt="The demo: tiles, lists, a media player and a gauge">
</picture>

| Climate | Statistics | Mushroom cards |
| --- | --- | --- |
| ![Thermostat, weather, light and history](docs/climate.png) | ![Humidifier and graphs in the light theme](docs/statistics.png) | ![Mushroom cards for all kinds of devices](docs/devices.png) |

These pictures show the demo, drawn by HAloha itself.

## Dip a toe in 🏖️

The demo needs no Home Assistant:

```sh
cargo run --release -- --demo
```

## Download 🥥

For a Raspberry Pi or a similar device without a desktop, there are finished packages for
64-bit and 32-bit systems, and for PCs with an Intel or AMD processor and Debian, under
[Releases](https://github.com/buechner/HAloha/releases).
See [Install it on a Raspberry Pi](#install-it-on-a-raspberry-pi). For other
computers, build HAloha with Rust, as in the commands here.

### On a Mac

The package `macos` is for Macs with Apple and with Intel processors, from macOS 11 on.
It is a program for the Terminal that opens a window:

```sh
cd ~/Downloads
tar xzf haloha-*-macos.tar.gz
cd haloha-*-macos/
xattr -d com.apple.quarantine haloha
./haloha --demo
```

The program is not registered with Apple, so macOS refuses to open it after a download with a browser.
The command with `xattr` allows it, for this one file. If it says `No such xattr`, all is fine already.

### On Android

There is a first version of an app for tablets and phones from Android 8 on. It is a native app like
the others, without a web view. It is not among the releases yet, and was only tried in the emulator with Android 15.
`android/build.sh` makes it, on a computer with Rust and Android Studio with version 30 or newer of the NDK. Then
install it with `adb install -r build/haloha-*-android-test.apk`.

It asks for the address and the token when it starts for the first time, and keeps both in its own
folder, which other apps cannot read. The back button opens the settings again.
The screen stays on while the app is open.

For a tablet on the wall, switch on "Start with the device" there. Android only lets a home screen
start by itself, so HAloha becomes one: choose it on the page of Android that opens. Then it is there after a restart
and with the home button. Switch it off again to get the usual home screen back.

## Connect it to Home Assistant 🌴

1. Create a long-lived access token in your Home Assistant profile (Security)
   and save it in a file named `ha_token` next to the configuration.
2. Copy `config.example.toml` to `config.toml` and set the URL.
3. `cargo run --release -- --config config.toml`

The viewer has all rights of the user who created the token. For a wall
display, create a separate user without administrator rights.

`--screenshot out.png` renders into a file instead of opening a window, and
`--tap x,y` taps first. `--help` lists all options.

## What works 🏄

| Area | Supported |
| --- | --- |
| Cards | tile, heading, button (also as `entity-button`), entities, entity, glance, gauge, sensor, picture, picture-entity, picture-glance, picture-elements, markdown, light, thermostat, humidifier, weather forecast, history graph, statistics graph, statistic, area, media control, calendar, alarm panel, activity (`logbook`), clock, date, entity filter, shortcut, alert, to-do list (also as `shopping-list`), timer list, webpage (pictures and camera streams only), toggle group, home summary, repairs, updates, discovered devices, empty state, distribution, plant status, energy (date selection with comparing the previous period or year, compare alert, distribution, usage, solar, gas and water graph, sources table, the two devices graphs, grid balance, sankey, the four gauges), power sources graph, power, water and gas sankey, water and gas flow sankey, grid, horizontal and vertical stack, conditional |
| Custom cards | `button-card`, `mini-graph-card`, `stack-in-card`, `vertical-stack-in-card`, and all cards of Mushroom, without the need to install them for the viewer |
| Languages | texts, dates, numbers and plurals in all 64 languages of Home Assistant, with `language` in the configuration or `--language fr`. Where its translation has gaps, the text is in English. In Arabic, Hebrew, Persian and Urdu the pages are mirrored as in the original, and Persian has its own calendar |
| Graphs | a tap or a finger moving sideways shows the exact values; a tap in the legend hides a line or bar, a long press shows only that one; a double tap zooms into the time around it, with a slider below to move on, and a second one shows all again; the arrow beside the title opens the graph in a large window |
| Features of tiles and thermostats | all sliders, mode rows, menus, buttons, favourites, bar gauge, trend graph, `date-set` and the forecasts of temperature and precipitation, and `area-controls` on area cards; lock and alarm codes; below the text or beside it |
| Details window | state and switch; brightness, colour, position, temperature, modes, volume and similar for lights, covers, valves, fans, thermostats, water heaters, humidifiers, media players and numbers; the source and sound mode of media players; fields to change numbers, dates, times, selections and texts; running automations, and scripts with their fields, counting, starting timers for a typed duration or with their presets, installing and skipping updates with their release notes and a backup; the members of groups and scenes, with a slider for a whole group, the next events of a calendar, the times of the sun, and the picture of a camera or image; the history of the last day, for sensors at once and for others by a button at the top; below it the activity of that day, where a tap shows who or what caused it; the ID, times and all attributes by the other button |
| Media | browsing what a player or Home Assistant offers, as a grid or a list, with search or a filter; playing it; text that is read aloud; grouping players of the same system. Buttons on the media control card and in the details window open it |
| To-do lists | checking off, adding, changing and deleting items, with description, due date and time; moving items by their handles, after choosing "Reorder items" in the menu |
| Calendars | adding events with `show_add_event`, changing and deleting them from their details, with place, description, whole days and repetitions; "only this event" or all future ones |
| Views | sections, masonry, panel and sidebar, with badges, headers, footers, backgrounds of views and sections, tabs, subviews and `visibility` |
| Actions | toggle, more-info, navigate, perform-action, confirmation; tap, double tap and hold |
| Other | live updates, reconnect, dark and light theme; the formats of numbers, dates and times and the first day of the week from your profile in Home Assistant |

A card that is not supported shows a notice in its place.

## Not yet 🐢

No rush, we are on island time. These are still missing or differ from the original:

- Standard cards: map. The webpage card (`iframe`) shows addresses of pictures and of camera streams (MJPEG), but no web pages:
  HAloha has no browser engine, and will not get one, because that would need more memory than everything else together.
  Pictures that are larger than the card get smaller instead of scrolling
- Pages of Home Assistant itself, such as its settings. The cards for repairs, updates and discovered devices
  show how many there are, and a tap says that the page cannot be opened
- Summaries of the home: things added to Home Assistant later are counted after connecting again
- Entities card: a `weblink` only opens pages of the dashboards, and nothing can be cast.
  On small screens, buttons in a row break into the next line instead of scrolling sideways
- Energy: downloading data. After a restart the cards show today again. The energy dashboard itself
  cannot be opened, because Home Assistant generates it in the browser. The dots
  of the distribution move ten times a second, to save power
- Graphs: zooming with two fingers, and of the sankey cards. A zoomed graph shows all of its time again after changing the page
- Activity card: it shows the latest 100 entries of its period. The arrow beside the title opens a large window
  instead of the activity page of Home Assistant. Devices that Home Assistant has since split into several
  are reported as missing
- Calendar: in a list, the headings of the days scroll away with the events
- To-do list: while an item is moved, a long list does not scroll by itself
- Media browser: uploading and managing files, and choosing a language or voice for text that is read aloud.
- Features of custom cards
- A few texts that only the viewer has are translated to German alone. The demo has English names in every language
- The keyboard on the screen has no letters for Chinese and Japanese. Typing them needs an input method, which a device
  without a desktop does not have
- Times are those of the time zone of
  this computer, also if the profile in Home Assistant is set to the time zone of the server
- History and statistics graph: the arrow beside the title opens a large
  window instead of the history page of Home Assistant, where other times and entities can be chosen
- Clock and date: other time zones are those that the system has installed in
  `/usr/share/zoneinfo`. A smooth second hand moves five times a second, to save power.
- Shortcut: Assist, websites and the pages of Home Assistant itself, such as the settings,
  cannot be opened here. An app of the supervisor is shown with its short name
- Moving pictures: an animated GIF shows its first image, and camera streams (MJPEG) show up to five images
  a second, fewer on slow devices. This also applies to cameras of Home Assistant with `camera_view: live`, without sound.
  Other cameras show a new still image every 10 seconds
- Styles of picture elements: position, size, colours, opacity, `translate` and
  `scale` work; rotation, blur, borders and shadows do not
- Markdown: free CSS, `ha-qr-code`, opening websites, and folding `<details>`.
  Text that is higher than a fixed card height is cut off
- Views: themes of single sections, and the background of a theme. A `background` shows one picture,
  and gradients of up to five colours in front of it and behind it, but no patterns of small gradients.
  Behind a page longer than two screens the picture is less sharp, to save memory.
  Of the badges, custom ones and the totals of the energy dashboard are missing. In a
  sidebar view on a small tablet, the width of the narrow column is estimated
- Details window: settings, changing the presets of timers, the map of a person, and
  websites with release notes. Cameras show moving pictures without sound or buttons, and values of attributes end after 200 lines.
  Scripts: fields for lists of texts, objects, templates, devices, floors, labels, colours and
  other rare kinds cannot be filled in, texts have one line, times have no seconds, and entities are only
  filtered by domain, class and features. The button "Run" in lists starts a script at once, also
  if it has required fields. The activity shows users with their initials
  instead of their picture, and its details name the cause but not the whole chain before it
- Dashboards that Home Assistant generates in the browser: the overview of the home, its pages for lights, climate, security
  and maintenance, the older dashboard with all entities and the one with areas are shown. The map, dashboards with a web page,
  those of custom cards, and sections made for a single device or a filter of entities are not. New areas and devices
  appear about half a minute later. Buttons that lead to settings are missing.
  Without a saved default dashboard, a tab of the overview lists the others.
  Set `display.dashboard` to always start with one of them
- Visibility conditions: times are those of this computer. Conditions such as `template`,
  `sun` and `zone` are evaluated by Home Assistant, which needs a version that knows the
  command `subscribe_condition`. Otherwise, and until the answer arrives, the card is hidden
- Other custom cards, and custom themes
- `button-card`: templates from other files (`button_card_templates_url`), cards
  inside of it, animations and HTML other than icons. Its scripts can be `return`
  with an expression that reads states and `variables`, such as
  `[[[ return entity.state === 'on' ? variables.color : 'gray' ]]]`; other scripts
  show a notice. The IDs of entities have to be written out somewhere in the card.
- `mini-graph-card`: animations, `icon_image`, and what only shows under a mouse,
  such as the value of a single point
- `vertical-stack-in-card`: `styles`
- Mushroom: `icon_animation`, and styles by `card_mod` and by themes. The chips for the
  side menu and the search only say that there is none. Templates need a connection, so
  the demo shows none

## Display without a desktop 🌋

```sh
cargo build --release --no-default-features --features kiosk
```

This draws directly to the screen on Linux through KMS. It runs well on a
Raspberry Pi 3 with Raspberry Pi OS Bookworm (64-bit). The device needs `seatd`,
and no desktop may be running. Build on the same or an older release of the
system: a build made on Trixie may not start on Bookworm.

It even runs on a Raspberry Pi 1 B, where scrolling is slow. There, `SLINT_BACKEND_LINUXFB=1 ./haloha`
worked best. Building on such a device takes very long; `pi/build.sh armhf` makes the program on another computer.

It uses a changed copy of Slint's output, in `vendor/`, which draws only what moved instead
of the whole screen. Look at `CHANGES-HALOHA.md` there before you update Slint.

### Install it on a Raspberry Pi

The packages are for Raspberry Pi OS or Debian, from version 12 (Bookworm). `dpkg --print-architecture`
shows which one your system needs:

| | |
| --- | --- |
| `arm64` | 64-bit systems. Tried on a Raspberry Pi 3; newer models should work too |
| `amd64` | PCs with a 64-bit Intel or AMD processor, such as a mini PC or an old laptop, with Debian. Not yet tried on a real one |
| `armhf` | 32-bit systems on all models, also the Raspberry Pi 1 and Zero. Tried on a Raspberry Pi 1 B. On the 1 and Zero, the installer sets `SLINT_BACKEND_LINUXFB=1` in `/etc/systemd/system/haloha.service.d/framebuffer.conf` |

Download the `.tar.gz` file and the `.sha256` file of the same name from
[Releases](https://github.com/buechner/HAloha/releases) to an empty folder on the device, and run there:

```sh
sha256sum --check haloha-*.sha256
tar xzf haloha-*.tar.gz
cd haloha-*/
sudo ./install.sh
```

The first command checks that the download is complete. The installer sets up `seatd` and a few libraries, asks for the address of Home Assistant and a
token, and starts HAloha now and at every boot. If a `config.toml` and `ha_token` are in
the same folder, it takes those. HAloha runs as a user of its own without
administrator rights, and starts again if it ever stops. The login prompt on the
first console is off meanwhile; Ctrl+Alt+F2 opens another one.

| | |
| --- | --- |
| Settings | `/etc/haloha/config.toml`, then `sudo systemctl restart haloha` |
| New token | `/etc/haloha/ha_token`, then the same |
| Messages | `journalctl -u haloha` |
| Stop, start | `sudo systemctl stop haloha`, `sudo systemctl start haloha` |
| Update | run `sudo ./install.sh` again with the new program; the settings stay |
| Remove | `sudo ./install.sh --uninstall`; the settings stay in `/etc/haloha` |

To make a package yourself, run `pi/build.sh`, for 32-bit systems `pi/build.sh armhf`, or for PCs `pi/build.sh amd64`, on any computer with Docker; for Macs, run `mac/build.sh` on a Mac. The result is in `build/`.

In this build, a keyboard opens on the screen when a text field is touched, for
new to-do items, events and codes with letters. It has the layout that is usual for `language`, with a second page for
letters with accents, or for Latin letters where the language has another script. In scripts without capital letters,
the shift key has more letters. Korean letters are put together to syllables. In Vietnamese, only the most common
letters with tones are there. With a real keyboard, turn it off with
`keyboard = false` under `[display]`. On a desktop, `keyboard = true` or
`--keyboard` turns it on.

### Fonts for other scripts

HAloha has the letters for all languages with Latin, Greek or Cyrillic script. For others, such as
Chinese, Hindi or Thai, it takes the fonts of the system, as a browser does. A desktop has them. On a device without
one, the installer adds what the `language` in the settings needs. For names in yet another language, or if you
start HAloha yourself, install a font by hand. Without one, the letters stay empty:

| Languages | Package |
| --- | --- |
| Chinese, Japanese, Korean | `fonts-noto-cjk` (93 MB), or `fonts-droid-fallback` (8 MB) with less beautiful bold letters |
| all others | `fonts-noto-core` (44 MB) |

A font only takes memory when its letters are on the screen, about 2 to 8 MB.

## Memory 🐚

A small footprint is a goal of this project. On macOS (2560 × 1600 pixels) the
release build takes about 50 to 65 MB, and about half of it are two copies of
the window contents, so a smaller display needs less. To keep it that way:

- Only the open view keeps its images, in the size of the screen.
- Texts, icons and registry entries are loaded for the entities of the dashboard only.
- At the start, the program runs itself again with settings that return freed
  memory to the system at once (`MallocLargeCache` on macOS, `MALLOC_…` on
  Linux with glibc, the latter not measured yet).

Measure with `footprint <pid>` on macOS before and after larger changes.

## Development 🤙

`cargo test` runs the tests. One of them replays events recorded from Home
Assistant 2026.12. On Debian and Ubuntu, building needs `cmake`, `clang`, `pkg-config`,
`libfontconfig-dev` and `libxkbcommon-dev`. One test is skipped without a font for Chinese, such as
`fonts-droid-fallback`.

For a release, raise the version in `Cargo.toml`, describe it in `CHANGELOG.md` and push a tag such as
`v0.2.0`. GitHub then runs the tests, builds both packages and creates a draft of the release, with
the text from the changelog.

## License 📜

GPL-3.0-only, see `LICENSE`. For parts from other projects see `NOTICE.md`.

*Mahalo* (thank you) to the people behind Home Assistant, Slint and the custom cards.
HAloha is not affiliated with Home Assistant or the Open Home Foundation.
