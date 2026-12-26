# Test plan: cost of animations on the Raspberry Pi

This is a task for an agent (or a person) with access to the Raspberry Pi. It
needs no other knowledge about the project. **Measure and report; do not commit
or push anything, and do not optimise the app.** All changes to the code below
are for the test only.

## What this is about

HAloha is a viewer for Home Assistant dashboards, in Rust with Slint 1.19.1. It
draws with the CPU (Slint's software renderer), to keep memory low. On the Pi it
runs without a desktop and draws directly to the screen (feature `kiosk`, Slint
backend `linuxkms`).

Some cards move all the time. One timer, the "beat", sets the global `Clock.seconds`,
and everything that moves follows it:

| What | Interval | Where | Demo view |
|---|---|---|---|
| Dots of the energy distribution | 100 ms | `BEAT` in `src/energy_flow.rs` | `energy` |
| Smooth second hand, long text that scrolls | 200 ms | `SMOOTH` in `src/clock_card.rs` | `time` |
| Second hand that ticks | 1000 ms | `TICK` in `src/clock_card.rs` | - |
| Pulsing alert | 100 ms | `STEP` in `src/tile_cards.rs` | - |

On a Mac, each step costs about 25 ms of CPU time (energy: 26 % of a core at 10
steps per second; time: 14 % at 5; a view without movement: 0 %). What it costs
on the Pi is unknown. A wall panel runs all day, so this matters.

## The questions

1. What does a step cost on the Pi, in ms of CPU time?
2. **Is the whole screen drawn again at each step, instead of only what moved?**
   This is the main suspicion, see below.
3. How much is drawing, and how much is bringing the picture to the screen?
4. Does it still look smooth, and does touch still react well?
5. Does the Pi get hot or slow down after a long time?

### Why the whole screen may be drawn

This comes from reading the source of `i-slint-backend-linuxkms` 1.19.1. It has not
been measured.

- `display/swdisplay/dumbbuffer.rs` uses three buffers in turn. When a buffer is
  used again, its `age` is 3.
- `renderer/sw.rs` only knows age 1 (`ReusedBuffer`) and 2 (`SwappedBuffers`).
  Anything else is `NewBuffer`, and that draws the full screen.
- These buffers are usually "write-combined" memory, which is slow to read. Soft
  edges and transparent colours read the pixels below them. The Skia renderer
  avoids this with a buffer in normal memory, the software renderer does not.

If this is true, the size of the moving part hardly matters on the Pi, and making
the dots cheaper to draw would be wasted work. The fix would then be in how
frames get to the screen.

There is a second way to the screen for comparison: with the environment variable
`SLINT_BACKEND_LINUXFB=1`, Slint draws into one buffer in normal memory, where only
changes are drawn, and then copies all of it to `/dev/fb0`.

## Rules

- Use the demo (`--demo`) for all measurements. It needs no Home Assistant and no
  token. Do not read, print or copy `/etc/haloha/ha_token` or `config.toml`.
- Ask the user before you install packages, reboot, change `/boot` or the CPU
  governor, or stop the service `haloha`. The panel is dark for the time of the test.
- Keep the installed `/usr/local/bin/haloha`. Put test builds in `~/haloha-test`.
- Put everything back at the end (see "Afterwards").
- Report numbers as measured. If a test does not work, say so, with the message.

## Preparation

### 1. Two test builds

Build on a computer with Docker, in a **copy** of the repository, from `main` with
the energy cards (commit `bedb319` or later). Note the commit.

Apply this patch in the copy. It allows other intervals without a new build:

```diff
--- a/src/app.rs
+++ b/src/app.rs
@@ fn set_beat(&self, window: &MainWindow, beat: Option<u64>) {
+        // Only for tests: HALOHA_TEST_BEAT=<ms>, or 0 for no movement.
+        let wanted = std::env::var("HALOHA_TEST_BEAT").ok().and_then(|v| v.parse::<u64>().ok());
+        let beat = beat.map(|b| wanted.unwrap_or(b)).filter(|b| *b > 0);
         let Some(beat) = beat.map(Duration::from_millis) else { return self.beat.stop() };
```

In `Cargo.toml`, set `strip = false` and add `debug = "line-tables-only"` under
`[profile.release]`, so that `perf` can show names. Leave everything else as it is.

- **Build A** (as shipped): `pi/build.sh`. Use only the program `haloha` from the
  package; do not run `install.sh`.
- **Build B** (for `/dev/fb0`): the same, but with
  `--no-default-features --features slint/backend-linuxkms-libinput` instead of
  `--features kiosk`. Without `libseat`, it opens devices itself. `seatd` probably
  refuses `/dev/fb0`. Check with `cargo tree -e features` that `libseat` is off. If it
  is not, or if the build fails, try test 4 with build A and report what happens.

Copy both to the Pi as `~/haloha-test/haloha-a` and `~/haloha-test/haloha-b`.

### 2. The Pi

Note: model, `cat /etc/os-release`, `uname -a`, screen and how it is connected,
resolution, `vcgencmd measure_temp`, `vcgencmd get_throttled`, `free -m`.

```sh
sudo systemctl stop haloha      # after asking
cat /sys/devices/system/cpu/cpu0/cpufreq/scaling_governor     # note it
echo performance | sudo tee /sys/devices/system/cpu/cpu*/cpufreq/scaling_governor   # after asking
```

With a fixed clock rate, the results can be compared. Test 1 is repeated once with
the original governor, because that is what users have.

`SLINT_DRM_MODE=list ./haloha-a --demo` lists the modes of the screen and ends.
Start build A as root or as a user in the group of `seatd`, with
`LIBSEAT_BACKEND=seatd`. Without a config, the demo writes nothing to `/etc`.

### 3. The script

Save as `~/haloha-test/measure.sh`:

```bash
#!/bin/bash
# measure.sh <label> <view> <program> [seconds]
# Variables such as HALOHA_TEST_BEAT are passed on to the program.
label=$1 view=$2 program=$3 seconds=${4:-60}
ticks=$(getconf CLK_TCK)
log=$(dirname "$0")/$label.log
cpu() { awk '{ sub(/.*\) /, ""); print $12 + $13 }' "/proc/$1/stat"; }
idle() { awk '/^cpu / { print $5 + $6 }' /proc/stat; }

SLINT_DEBUG_PERFORMANCE=refresh_lazy,console "$program" --demo --view "$view" >"$log" 2>&1 &
pid=$!
sleep 15
kill -0 $pid 2>/dev/null || { echo "$label: the program ended"; tail -5 "$log"; exit 1; }
lines=$(wc -l <"$log") c0=$(cpu $pid) i0=$(idle) t0=$(date +%s.%N)
sleep "$seconds"
c1=$(cpu $pid) i1=$(idle) t1=$(date +%s.%N)
frames=$(tail -n +$((lines + 1)) "$log" | awk '/average frames per second/ { for (i = 1; i < NF; i++) if ($i == "second:") { s += $(i + 1); n++ } } END { if (n) printf "%.2f", s / n; else print 0 }')
pss=$(awk '/^Pss:/ { print $2 }' "/proc/$pid/smaps_rollup")
awk -v l="$label" -v c="$((c1 - c0))" -v i="$((i1 - i0))" -v h="$ticks" -v a="$t0" -v b="$t1" -v f="$frames" -v p="$pss" -v n="$(nproc)" 'BEGIN {
    s = b - a; ms = c / h * 1000
    printf "%s | app %.1f %% of a core | system %.1f %% of a core | %.2f frames/s | %s ms per frame | %.0f MB\n",
        l, ms / s / 10, (n - i / h / s) * 100, f, (f > 0 ? sprintf("%.1f", ms / s / f) : "-"), p / 1024
}' | tee -a "$(dirname "$0")/results.txt"
vcgencmd measure_temp; vcgencmd get_throttled
kill $pid; wait $pid 2>/dev/null
```

"system" also contains work of the kernel for the screen, which "app" does not. The
frames per second come from Slint. If they are 0 although something moves, look at
the format in the log and use steps per second = 1000 / interval instead. In the log,
"dirty" is the area that was drawn; it is **not** set when the full screen was drawn,
so an empty area does not mean that nothing was drawn.

Run each measurement three times and report the middle one and the spread.

## Tests

### Test 1: What does it cost today?

Build A, for `statistics` (nothing moves), `energy` and `time`. Then `energy` once more
with the original CPU governor.

*For what:* the size of the problem. `statistics` must be close to 0 %; otherwise
something else uses the CPU, and that has to be found first.

### Test 2: Cost of one step

Build A, view `energy`, with `HALOHA_TEST_BEAT` = 0, 1000, 500, 200, 100, 50.

*For what:* if the CPU time rises in a straight line, "ms per frame" is the true
cost of a step, and fewer steps save as much as expected. If the frames per second
stay below what was asked for (such as 14 instead of 20), the Pi is at its limit;
note from where on. The value for 0 shows what the view costs without movement.

### Test 3: Does the cost depend on what moves, or on the screen?

a) Build A with `HALOHA_TEST_BEAT=200`: `energy` against `time`. In `time`, the moving
part is much smaller, but the views also differ otherwise. So this is only a hint.

b) Build A, view `energy`, `HALOHA_TEST_BEAT=200`, in two resolutions: the normal one, and
the smallest that the screen offers (`SLINT_DRM_MODE=<index>`). The moving card must be
completely visible in both; check on the screen.

*For what:* if the whole screen is drawn, the cost follows the number of pixels of the
screen, and `time` costs a lot too. If only changes are drawn, (b) hardly differs. Give
the ratio of the pixels and the ratio of the ms per frame.

### Test 4: The other way to the screen (the most important one)

View `energy` and `time`, `HALOHA_TEST_BEAT=100`, as root:

- build B without anything else (three buffers, as today)
- build B with `SLINT_BACKEND_LINUXFB=1` (only changes, then a full copy)

Look at the screen too: does the picture appear, are the colours right, does it flicker
or tear? Compare build B without the variable to build A; they should be alike. Check
in the log that `/dev/fb0` was really used and that Slint did not report an error.

*For what:* this shows without any change to Slint what drawing only the changes would
save. If build B with the variable is clearly cheaper, the suspicion is confirmed.

### Test 5: Where does the time go?

`perf` (package `linux-perf`, ask first), while build A shows `energy` with
`HALOHA_TEST_BEAT=100`:

```sh
sudo perf record -F 199 -g -p <pid> -- sleep 30
sudo perf report --no-children --sort dso,symbol --stdio | head -60
```

Do the same for build B with `SLINT_BACKEND_LINUXFB=1`. Put the shares together in groups:
paths (`zeno`, `draw_mask`, `render_path…`), text and glyphs, rectangles and backgrounds,
blending, copying (`memcpy`, `copy_to_framebuffer`), layout and properties of Slint, own code
(`haloha`), kernel (`drm`, `vc4`, page flip).

*For what:* the biggest group decides what is worth building. If the graphs and the
table show up although only dots move, that also proves full drawing.

### Test 6: What does a person see?

With the user in front of the screen, build A, view `energy`: intervals 50, 100, 200 and
500 ms. Which one still looks good? Which is the slowest that is acceptable? Meanwhile
scroll, change the view and tap the date in the date card: does it react at once? Do the
same without movement (`HALOHA_TEST_BEAT=0`) to compare.

*For what:* the right interval is a matter of taste. A slow touch is worse than a dot that
jerks.

### Test 7: Long run

Build A, view `energy`, normal interval and original governor, 60 minutes. Every minute:
temperature, `get_throttled`, CPU clock (`vcgencmd measure_clock arm`), CPU time and memory
(Pss) of the program.

*For what:* a panel in a case gets warmer than one on a table. `get_throttled` other than
`0x0` means that the Pi slows down or the power supply is weak. Memory must not grow.

### Only if test 4 confirms the suspicion: Test 8, a trial fix

Copy `i-slint-backend-linuxkms` 1.19.1 and use it with `[patch.crates-io]` in the copy of
the project. In `renderer/sw.rs`, draw into a buffer in normal memory that is kept between
frames (`ReusedBuffer`, first frame `NewBuffer`), and copy it to the mapped buffer after that.
Mind the row length of the mapped buffer (`stride`).

- Variant 1: copy the whole picture each time. It is simple and always right.
- Variant 2: copy only what changed. `renderer.render` returns the area that was drawn.
  Because there are three buffers, each needs the areas of the last three frames.

Measure both like test 2 with 100 ms, and look for leftovers of old pictures when
scrolling and changing views. Note the additional memory (about 4 bytes per pixel of the
screen).

*For what:* this keeps the clean way to the screen, and would be a change to offer to Slint.

## What follows from the results

| Result | Consequence |
|---|---|
| Test 4 with `/dev/fb0` clearly cheaper, test 3b follows the pixels | The whole screen is drawn. Fix that first (test 8). It helps all updates, not only animations |
| Little difference in test 4, `perf` shows paths and blending | Drawing the card is the problem: move fewer dots per step, or keep the still part as a picture |
| `perf` shows mostly copying or the kernel | Only fewer steps or a pause help |
| `energy` below about 5 % of a core, no heat | Nothing to do on the Pi; the cost on the Mac is a matter of its own |
| Frames get lost, or touch is slow | Longer interval in the kiosk build, whatever else is done |

A pause after some time without a touch is planned in any case, and so is a setting for
the animations (full, reduced, off). The results decide on their defaults.

## Afterwards

```sh
echo <original governor> | sudo tee /sys/devices/system/cpu/cpu*/cpufreq/scaling_governor
sudo systemctl start haloha
systemctl status haloha --no-pager
```

Ask the user whether `~/haloha-test` and packages that were installed for the test can go.

## The report

1. Device, system, screen, resolution, commit, governor.
2. One table with all rows of `results.txt` (middle of three, and the spread).
3. The `perf` groups in percent, for both ways to the screen.
4. An answer to each of the five questions, in one or two sentences.
5. Is the suspicion about the full screen confirmed, refuted or still open? Why?
6. What did not work or was not tested.
7. The recommendation from the table above.

## Afterwards: checking the fix

The tests confirmed the suspicion: at 1024x600 and 100 ms, the energy view took 38.1 % of a
core, and 8.0 % with variant 2 of test 8. That is now part of the kiosk build, see
`vendor/i-slint-backend-linuxkms/CHANGES-HALOHA.md`. It was written anew and has not run on
a Pi yet, so please check with the package of `pi/build.sh`:

1. Test 8 again: CPU, frames per second and memory of `--demo --view energy`. About 8 % of
   a core and 10 frames per second are expected.
2. Test 6: scrolling, changing views, and opening and closing a window for 90 seconds.
   There must be no leftovers of old pictures.
3. Scrolling and dragging a slider, with this build and the one before. These draw large
   parts, and were not measured yet.
4. If the screen is turned (`SLINT_KMS_ROTATION`): the same look again.

There is no need to test timers for each dot again. Dots with timers of their own that are
out of step make each frame cheaper, because it moves only some of them, but need more
frames: 12.7 % of a core at 20 frames per second, against 8.0 % at 10 for the same
movement. HAloha moves all dots with one timer.
