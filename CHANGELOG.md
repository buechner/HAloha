# Changelog

The text below the heading of a version becomes the notes of its release on GitHub.

## 0.2.1

HAloha now also shows the dashboards that Home Assistant generates itself, zooms graphs with two
fingers, and fills in many more fields of scripts.

- Generated dashboards: the overview of the home with its pages for lights, climate, security and
  maintenance, the energy dashboard, the older one with all entities and the one with areas.
  Without a saved default dashboard, HAloha starts with the overview
- Badges with the totals of the energy dashboard
- Graphs: zooming with two fingers, also on the trackpad of a Mac and for the sankey cards. They stay
  zoomed when the page changes
- Scripts: fields for lists of texts, texts with several lines, templates, devices, floors, labels,
  colours, targets, icons and media, seconds in times, and a search in long lists. Entities are also
  filtered by unit and device
- Without a desktop: touches arrive at the right place if the screen is turned with `SLINT_KMS_ROTATION`
- "Run" in lists opens the window of a script if it has fields
- Activity: pictures of users, and the whole chain of causes
- Administrators can change the presets of timers
- Times are in the time zone of the server if the profile in Home Assistant says so
- Calendar lists keep the day in view, and long to-do lists scroll while an item is moved

Download the `.tar.gz` file for your system: `linux-arm64` for a Raspberry Pi with a 64-bit system,
`linux-armhf` for one with a 32-bit system, `linux-amd64` for a PC with Debian. The command
`dpkg --print-architecture` shows which one it is. Then follow
[Install it on a Raspberry Pi](https://github.com/buechner/HAloha#install-it-on-a-raspberry-pi).
For a Mac, take `macos` and follow [On a Mac](https://github.com/buechner/HAloha#on-a-mac).
To update, do the same; your settings stay.

## 0.2.0

HAloha now speaks all 64 languages of Home Assistant, plays and groups media, and also
runs on 32-bit systems, PCs and Macs.

- A second package for 32-bit systems (`armhf`), for all models from the Raspberry Pi 1 and
  Zero on. Tried on a Raspberry Pi 1 B.
- A package for PCs with an Intel or AMD processor and Debian (`amd64`), such as a mini PC or an
  old laptop. Not yet tried on a real one.
- A program for the Mac, with Apple or Intel processors, that opens a window
- All languages of Home Assistant, also those written from right to left, with matching
  layouts of the keyboard on the screen
- Media: browse and search what a player offers, play it, have a text read aloud, group
  players, and choose the source and sound mode
- New cards: webpage (pictures and camera streams only), timer list, toggle group, home
  summary, repairs, updates, discovered devices, empty state, grid balance, power sources,
  the second graph per device, and the flow cards for energy, power, water and gas
- Energy: comparing with the previous period or year, with the card `energy-compare`, and the
  capacity of a battery can come from a sensor
- Moving pictures of cameras with `camera_view: live`
- Graphs: zooming with a double tap, and long legends scroll
- Details windows: fields of scripts, presets of timers, and a slider for old groups
- `SLINT_BACKEND_LINUXFB=1`, which is faster on a Raspberry Pi 1, also works with the installed service.

Download the `.tar.gz` file for your system: `linux-arm64` for a Raspberry Pi with a 64-bit system,
`linux-armhf` for one with a 32-bit system, `linux-amd64` for a PC with Debian. The command
`dpkg --print-architecture` shows which one it is. Then follow
[Install it on a Raspberry Pi](https://github.com/buechner/HAloha#install-it-on-a-raspberry-pi).
For a Mac, take `macos` and follow [On a Mac](https://github.com/buechner/HAloha#on-a-mac).
To update, do the same; your settings stay.

## 0.1.0

The first version, for trying out. HAloha shows and controls the dashboards you
already have in Home Assistant, without a browser.

- Most standard cards, including those for energy, calendars and to-do lists, and the
  custom cards `button-card`, `mini-graph-card`, `stack-in-card`, `vertical-stack-in-card`
  and Mushroom. The README lists what works and what is still missing.
- Details windows with controls, history and activity
- Live updates, dark and light theme, English and German
- A package for a Raspberry Pi or a similar device with a 64-bit system and no desktop,
  with an installer that starts HAloha at every boot. It needs Raspberry Pi OS
  or Debian 12 (Bookworm) or newer. It was tried on a Raspberry Pi 3.

To install it, download the `.tar.gz` file and follow
[Install it on a Raspberry Pi](https://github.com/buechner/HAloha#install-it-on-a-raspberry-pi).
