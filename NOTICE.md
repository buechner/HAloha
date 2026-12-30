# Notices

HAloha is not affiliated with Home Assistant or the Open Home Foundation.

- **Home Assistant frontend and core**, Apache License 2.0
  (`LICENSE-APACHE-home-assistant.md`). Sizes, colours, default actions and state
  rules in `src/` and `ui/` were ported from TypeScript and CSS to Rust and
  Slint. `assets/ha/` contains an image, icon and translation data from release 2026.12.3,
  and `assets/texts/` has texts from the translations of the frontend 20261125.7.
- **Apache ECharts** 6.1.0 (https://echarts.apache.org), Apache License 2.0, the
  same text as in `LICENSE-APACHE-home-assistant.md`. Copyright 2017-2026 The
  Apache Software Foundation. `src/time_axis.rs`, `src/history.rs` and
  `src/statistics.rs` port how it places ticks, labels and bars and how it
  rounds lines.
- **node-vibrant** 4.0.4 (https://github.com/Vibrant-Colors/node-vibrant), MIT
  License (`LICENSE-MIT-node-vibrant.md`). `src/image_colors.rs` ports how it finds the
  main colours of an image.
- **button-card** 7.1.1 (https://github.com/custom-cards/button-card), MIT License
  (`LICENSE-MIT-button-card.md`). `src/button_card.rs` ports its sizes and defaults,
  `src/button_templates.rs` how it merges templates.
- **mini-graph-card** 0.13.0 (https://github.com/kalkih/mini-graph-card), MIT License
  (`LICENSE-MIT-mini-graph-card.md`). `src/mini_graph_card.rs` ports its sizes,
  defaults and how it groups readings.
- **stack-in-card** 0.2.0 (https://github.com/custom-cards/stack-in-card) and
  **vertical-stack-in-card** 1.1.4 (https://github.com/ofekashery/vertical-stack-in-card),
  MIT License (`LICENSE-MIT-stack-in-card.md`, `LICENSE-MIT-vertical-stack-in-card.md`).
  `src/stack_in_card.rs` ports how they place their cards.
- **Mushroom** 5.5.1 (https://github.com/piitaya/lovelace-mushroom), Apache License 2.0,
  the same text as in `LICENSE-APACHE-home-assistant.md`. `src/mushroom.rs`,
  `src/mushroom_chips.rs`, `src/mushroom_devices.rs` and `src/mushroom_template.rs` port
  its sizes, colours and defaults.
- **FullCalendar** 7.1.5 (https://fullcalendar.io), MIT License
  (`LICENSE-MIT-fullcalendar.md`). `src/calendar_layout.rs` ports how it places events
  in the days of a month, and `assets/texts/` has three texts of each of its languages.
- **Unicode CLDR** 48 (https://cldr.unicode.org), Unicode License V3 (`LICENSE-UNICODE.txt`).
  `assets/texts/` has its names of months and days, formats of dates and numbers, and plurals.
  The program also has the dictionaries of Unicode ICU, which find the words in Chinese, Japanese and Thai texts.
- **rrule.js** 2.8.1 (https://github.com/jkbrzt/rrule), BSD 3-Clause License
  (`LICENSE-BSD-rrule.md`). `src/calendar.rs` ports how it describes repeating events.
- **Material Design Icons** 7.4.47 by Pictogrammers
  (`assets/fonts/LICENSE-MaterialDesignIcons.txt`).
- **Roboto**, Apache License 2.0 (`assets/fonts/LICENSE-Roboto.txt`). Light, bold,
  italic and bold italic are reduced to Latin, Greek and Cyrillic characters, and the
  Vietnamese ones were added again.
- **Roboto Mono**, SIL Open Font License 1.1
  (`assets/fonts/LICENSE-RobotoMono.txt`), reduced in the same way.
- **Slint**, used under GPL-3.0-only. `vendor/i-slint-backend-linuxkms` is a
  changed copy of its output for screens without a desktop; `CHANGES-HALOHA.md` there says
  what is different.
