// Writes the texts and formats of each language into a file of its own.
//
//   node assets/texts/make.mjs <translations> <locales>
//
// <translations> is the folder `static/translations` of the package `home-assistant-frontend`,
// <locales> the folder `locales` of the npm package `fullcalendar`. The names of months, the
// formats of dates and numbers and the plurals are those of Node.js, which are the same as
// in Chrome: both use ICU with the data of the Unicode CLDR.
//
// A line has a key and its text. The lines are sorted, because `src/texts.rs` searches in them.

import { readFileSync, readdirSync, writeFileSync, existsSync } from "node:fs";
import { join } from "node:path";

const LANGUAGES = `af ar bg bn bs ca cs cy da de el en en-GB eo es es-419 et eu fa fi fr fy ga gl gsw he hi hr hu hy id is it ja ka ko lb lt lv mk ml nb nl nn
  pl pt pt-BR ro ru sk sl sq sr sr-Latn sv ta te th tr uk ur vi zh-Hans zh-Hant`.split(/\s+/);
const here = import.meta.dirname;
const [translations, locales] = process.argv.slice(2);
const KEYS = JSON.parse(readFileSync(join(here, "keys.json"), "utf8"));
const OWN = JSON.parse(readFileSync(join(here, "own.json"), "utf8"));

const files = readdirSync(translations, { recursive: true }).filter((f) => f.endsWith(".json"));
function load(language) {
  const out = {};
  for (const file of files) {
    const name = file.split("/").pop().replace(/(-[0-9a-f]{32})?\.json$/, "");
    if (name === language) Object.assign(out, JSON.parse(readFileSync(join(translations, file), "utf8")));
  }
  // Some translations have a text of another language in between.
  if (!["ar", "fa", "ur"].includes(language)) {
    for (const [key, text] of Object.entries(out)) if (/[\u0600-\u06ff]/.test(text)) delete out[key];
  }
  return out;
}

// The words of a calendar come from its own package.
function calendar(language) {
  const lower = language.toLowerCase();
  const names = { "zh-hans": "zh-cn", "zh-hant": "zh-tw" };
  const path = [names[lower] ?? lower, lower.split("-")[0]].map((n) => join(locales, n, "global.js")).find(existsSync);
  if (!path) return undefined;
  const list = [];
  new Function("FullCalendar", readFileSync(path, "utf8"))({ Shared: { F: list } });
  return list[0];
}

const LETTERS = { zero: "z", one: "o", two: "t", few: "f", many: "m", other: "x" };

/// Texts for each kind of number out of one text with ICU's `plural`.
function plurals(text, kinds) {
  const start = text.search(/\{\s*\w+\s*,\s*plural\s*,/);
  if (start < 0) return Object.fromEntries(kinds.map((k) => [k, text]));
  let depth = 0, end = start;
  do {
    if (text[end] === "{") depth += 1;
    if (text[end] === "}") depth -= 1;
    end += 1;
  } while (depth);
  const inner = text.slice(start + 1, end - 1);
  const name = inner.match(/\w+/)[0];
  const options = {};
  for (let at = inner.indexOf("plural") + 6; at < inner.length; ) {
    const head = inner.slice(at).match(/^[\s,]*(=?\w+)\s*\{/);
    if (!head) break;
    let from = at + head[0].length, to = from, open = 1;
    while (open) {
      if (inner[to] === "{") open += 1;
      if (inner[to] === "}") open -= 1;
      to += 1;
    }
    options[head[1]] = inner.slice(from, to - 1).replaceAll("#", `{${name}}`);
    at = to;
  }
  return Object.fromEntries(kinds.map((k) => {
    const part = (k === "one" ? options["=1"] : undefined) ?? options[k] ?? options.other;
    // A text can have several.
    return [k, plurals(text.slice(0, start) + part + text.slice(end), [k])[k]];
  }));
}

const problems = [];

function build(language) {
  const out = {};
  const own = load(language);
  const english = language === "en";
  // Some Vietnamese texts have accents as letters of their own, which not every font has.
  const put = (key, text) => {
    if (typeof text === "string" && text.trim()) out[key] = (language === "vi" ? text.normalize("NFC") : text).replace(/\s*\n\s*/g, " ").trimEnd().replaceAll("''", "'");
  };
  const main = language.split("-")[0];
  for (const [key, from] of Object.entries(KEYS)) put(key, own[from]);
  for (const [key, texts] of Object.entries(OWN)) put(key, english ? texts.en : main === "de" ? texts.de : undefined);
  const ends = (key, from) => own[from] && put(key, `${own[from]}:`);
  ends("event.start", "ui.components.calendar.event.start");
  ends("event.end", "ui.components.calendar.event.end");
  ends("task.due", "ui.components.todo.item.due");
  const energy = "ui.panel.lovelace.cards.energy";
  // The number comes with its unit.
  put("energy.total_used", own[`${energy}.energy_gas_graph.total_consumed`]?.replace(/\{num\}\s*\{unit\}/, "{num}"));
  put("energy.total_produced", own[`${energy}.energy_solar_graph.total_produced`]?.replace(/\{num\}\s*kWh/, "{num}"));
  for (const key of ["energy.total_used", "energy.total_produced"]) if (/\{unit\}|kWh/.test(out[key] ?? "")) { problems.push([language, key, out[key]]); delete out[key]; }
  for (const [key, name, slot] of [["distribution.domains", "domain_mismatch", "{domains}"], ["distribution.classes", "device_class_mismatch", "{classes}"]]) {
    const text = own[`ui.panel.lovelace.cards.distribution.${name}`]?.trim();
    if (text?.endsWith(slot)) put(key, text.slice(0, -slot.length).trim());
    else if (text) problems.push([language, key, text]);
  }

  // The kind of each number below 200; those above repeat the last hundred.
  const rules = new Intl.PluralRules(language);
  out["plural"] = Array.from({ length: 200 }, (_, n) => LETTERS[rules.select(n)]).join("");
  const sample = {};
  for (let n = 0; n < 200; n += 1) sample[rules.select(n)] ??= n;
  const kinds = Object.keys(sample);
  for (const [key, from] of [
    ["log.devices_gone", "ui.card.logbook.device_not_found"],
    ["energy.other_devices", `${energy}.energy_devices_detail_graph.other_devices`],
    ["todo.remove", "ui.panel.lovelace.cards.todo-list.delete_confirm_text"],
    ["toggle.some", "ui.card.toggle-group.some_on"],
    ["repairs.count", "ui.card.repairs.count_issues"],
    ["updates.count", "ui.card.updates.count_updates"],
    ["discovered.count", "ui.card.discovered-devices.count_devices"],
    ["summary.alerts.count", "ui.card.home-summary.count_active_alerts"],
    ["summary.light.count", "ui.card.home-summary.count_lights_on"],
    ["summary.locks.count", "ui.card.home-summary.count_locks_unlocked"],
    ["summary.alarms.count", "ui.card.home-summary.count_alarms_disarmed"],
    ["summary.warnings.count", "ui.card.home-summary.count_warnings"],
    ["media.not_shown", "ui.components.media-browser.not_shown"],
    ["target.entities", "ui.components.target-picker.entities_count"],
    ["summary.media_players.count", "ui.card.home-summary.count_media_playing"],
    ["summary.batteries.count", "ui.card.home-summary.count_maintenance_low_battery_issues"],
    ["summary.problems.count", "ui.card.home-summary.count_maintenance_problem_issues"],
    ["summary.unavailable.count", "ui.card.home-summary.count_maintenance_issues_unavailable_battery_entities"],
    ["summary.persons.count", "ui.card.home-summary.count_persons_home"],
  ]) {
    if (!own[from]) continue;
    for (const [kind, text] of Object.entries(plurals(own[from], kinds))) put(`${key}.${LETTERS[kind]}`, text.replace("{number}", "{count}"));
  }
  put("todo.remove", own["ui.panel.lovelace.cards.todo-list.delete_confirm_title"]);

  // English is not in the package as a language, because it is what the program itself has.
  const words = calendar(language)?.moreLinkText ? calendar(language) : language === "en" ? { allDayText: "all-day", noEventsText: "No events to display", moreLinkText: "more" } : undefined;
  if (words) {
    put("all_day", words.allDayText);
    put("no_events", words.noEventsText);
    const more = words.moreLinkText;
    put("calendar.more", typeof more === "function" ? more(5).replace("5", "{count}") : more && `+{count} ${more}`);
  }

  // Times and dates. The program puts in the digits of the language itself.
  const plain = `${language}-u-nu-latn`;
  for (const [key, count] of [["second", 1], ["seconds", 30]]) {
    const parts = new Intl.NumberFormat(plain, { style: "unit", unit: "second", unitDisplay: "long" }).formatToParts(count);
    put(key, parts.filter((part) => part.type === "unit").map((part) => part.value).join("").trim());
  }
  const gregorian = (month, date = 5, hour = 8) => new Date(2026, month, date, hour, 4, 9);
  const persian = new Intl.DateTimeFormat(plain).resolvedOptions().calendar === "persian";
  // The same day of the same month in the calendar of the language. Its first six months have 31 days.
  const day = (month, date = 5, hour = 8) =>
    persian ? new Date(2026, 2, 20 + date + 30 * month + Math.min(month, 6), hour, 4, 9) : gregorian(month, date, hour);
  const parts = (options, at) => new Intl.DateTimeFormat(plain, options).formatToParts(at);
  const text = (options, at) => new Intl.DateTimeFormat(plain, options).format(at);
  const twelve = Array.from({ length: 12 }, (_, m) => m);
  const lists = {
    M: twelve.map((m) => text({ month: "long" }, day(m))),
    B: twelve.map((m) => text({ month: "short" }, day(m))),
    // 5 January 2026 is a Monday.
    W: twelve.slice(0, 7).map((d) => text({ weekday: "long" }, gregorian(0, 5 + d))),
    E: twelve.slice(0, 7).map((d) => text({ weekday: "short" }, gregorian(0, 5 + d))),
  };
  // Elsewhere the first letter of the name is the same.
  const narrow = twelve.slice(0, 7).map((d) => text({ weekday: "narrow" }, gregorian(0, 5 + d)));
  if (!/[a-z\u0370-\u04ff]/i.test(narrow.join(""))) lists.N = narrow;
  // Many languages have another form beside a day.
  const variants = { month: ["M", "B"], weekday: ["W", "E"] };
  const beside = (type, options, isLong = options[type] === "long") => {
    const got = type === "month"
      ? twelve.map((m) => parts(options, day(m)).find((p) => p.type === "month").value)
      : twelve.slice(0, 7).map((d) => parts(options, gregorian(0, 5 + d)).find((p) => p.type === "weekday").value);
    const [long, short] = variants[type];
    const letter = isLong ? long : short;
    for (const name of [letter, letter + "1", letter + "2", letter + "3"]) {
      lists[name] ??= got;
      if (lists[name].join("|") === got.join("|")) return name;
    }
    throw new Error(`${language}: too many forms`);
  };
  const numeric = (value, one, two) => (value.length === 2 && value.startsWith("0") ? two : one);
  const token = (part, options, suffix = "") => {
    switch (part.type) {
      case "literal": case "era": return part.value;
      case "day": return `{${numeric(part.value, "d", "dd")}${suffix}}`;
      case "month": return /^\d+$/.test(part.value) ? `{${numeric(part.value, "m", "mm")}${suffix}}` : `{${beside("month", options)}${suffix}}`;
      case "weekday": return `{${beside("weekday", options)}}`;
      case "year": return `{${part.value.length === 2 ? "yy" : "y"}${suffix}}`;
      case "hour": return `{${options.hourCycle === "h12" ? numeric(part.value, "i", "ii") : numeric(part.value, "h", "hh")}}`;
      case "minute": return "{min}";
      case "second": return "{sec}";
      case "dayPeriod": return "{a}";
      default: throw new Error(`${language}: ${part.type}`);
    }
  };
  const shape = (options, at = day(0)) => parts(options, at).map((p) => token(p, options)).join("");
  const styled = (dateStyle) => {
    const options = { dateStyle };
    return parts(options, day(0)).map((p) => {
      if (p.type !== "month" && p.type !== "weekday") return token(p, options);
      if (/^\d+$/.test(p.value)) return token(p, options);
      return `{${beside(p.type, options, p.type === "weekday" || dateStyle === "long" || dateStyle === "full")}}`;
    }).join("");
  };

  const y = "numeric", d = "numeric", two = "2-digit";
  out["date.long"] = shape({ year: y, month: "long", day: d });
  out["date.medium"] = shape({ year: y, month: "short", day: d });
  out["date.short"] = shape({ month: "short", day: d });
  out["date.numeric"] = shape({ year: y, month: "numeric", day: d });
  out["date.month"] = shape({ year: y, month: "long" });
  out["date.year"] = shape({ year: y });
  out["date.weekday"] = shape({ weekday: "long", month: "long", day: d });
  out["date.weekday_short"] = shape({ weekday: "short", month: "short", day: d });
  for (const style of ["short", "medium", "long", "full"]) out[`style.${style}`] = styled(style);

  const h12 = { hour: "numeric", hourCycle: "h12" };
  out["time.24"] = shape({ hour: "numeric", minute: two, hourCycle: "h23" });
  out["clock.24"] = shape({ hour: two, minute: two, hourCycle: "h23" });
  out["seconds.24"] = shape({ hour: "numeric", minute: two, second: two, hourCycle: "h23" });
  out["exact.24"] = shape({ hour: two, minute: two, second: two, hourCycle: "h23" });
  out["hour.24"] = shape({ hour: two, hourCycle: "h23" });
  out["clock.12"] = shape({ ...h12, minute: two });
  out["exact.12"] = shape({ ...h12, minute: two, second: two });
  out["hour.12"] = shape(h12);
  // Of the custom card for small graphs.
  out["mini.24"] = shape({ weekday: "short", day: d, hour: two, minute: two, hourCycle: "h23" });
  out["mini.12"] = shape({ weekday: "short", day: d, ...h12, minute: two });
  const half = (hour) => parts({ ...h12, minute: two }, day(0, 5, hour)).find((p) => p.type === "dayPeriod")?.value;
  out["am"] = half(8);
  out["pm"] = half(20);

  // Where the date and the time are in a text with both.
  for (const [key, month] of [["both.long", "long"], ["both.short", "short"]]) {
    for (const [name, clock] of [["", { hour: two, minute: two, hourCycle: "h23" }], [".exact", { hour: two, minute: two, second: two, hourCycle: "h23" }]]) {
      const whole = text({ year: y, month, day: d, ...clock }, day(0));
      const date = text({ year: y, month, day: d }, day(0)), time = text(clock, day(0));
      const found = whole.replace(time, "{time}").replace(date, "{date}");
      if (!found.includes("{time}") || !found.includes("{date}")) problems.push([language, key + name, whole, date, time]);
      else if (name === "") out[key] = found;
      else if (found !== out[key]) problems.push([language, key + name, found, out[key]]);
    }
  }

  // Two dates. What they share is written once.
  const range = (from, to) => {
    const options = { year: y, month: "short", day: d };
    return new Intl.DateTimeFormat(plain, options).formatRangeToParts(from, to).map((p, index, all) => {
      const second = p.source === "endRange" || (p.source === "shared" && !all.slice(index).some((q) => q.source === "endRange"));
      return token(p, options, p.type === "literal" ? "" : second ? ":2" : ":1");
    }).join("");
  };
  out["range.month"] = range(day(0, 5), day(0, 8));
  out["range.year"] = range(day(0, 5), day(1, 3));
  out["range"] = range(new Date(2025, 2, 5), day(0, 3));

  // How long ago something was.
  for (const [style, name] of [["long", "ago"], ["short", "ago_short"]]) {
    const relative = new Intl.RelativeTimeFormat(language, { numeric: "auto", style });
    for (const unit of ["second", "minute", "hour", "day", "week", "month", "year"]) {
      for (const n of [-2, -1, 0, 1, 2]) {
        const got = relative.formatToParts(n, unit);
        if (!got.some((p) => p.type === "integer")) out[`${name}.${unit}.${n}`] = got[0].value;
      }
      for (const kind of kinds) {
        // A number with a name of its own cannot be the sample.
        const n = Array.from({ length: 200 }, (_, i) => i).find((i) => rules.select(i) === kind && relative.formatToParts(i, unit).some((p) => p.type === "integer") && relative.formatToParts(-i, unit).some((p) => p.type === "integer")) ?? sample[kind];
        const with_ = (n) => new Intl.RelativeTimeFormat(language, { numeric: "always", style }).formatToParts(n, unit).map((p) => (p.type === "integer" ? "{n}" : p.value)).join("");
        out[`${name}.${unit}.past.${LETTERS[kind]}`] = with_(n === 0 ? -0 : -n);
        out[`${name}.${unit}.next.${LETTERS[kind]}`] = with_(n);
      }
    }
  }
  for (const unit of ["second", "minute", "hour", "day", "week", "month", "year"]) {
    const format = new Intl.NumberFormat(language, { style: "unit", unit, unitDisplay: "long" });
    for (const kind of kinds) out[`unit.${unit}.${LETTERS[kind]}`] = format.formatToParts(sample[kind]).map((p) => (p.type === "integer" ? "{n}" : p.value)).join("");
  }
  const joined = new Intl.ListFormat(language, { type: "unit", style: "long" });
  put("units.2", joined.format(["{1}", "{2}"]));
  put("units.3", joined.format(["{1}", "{2}", "{3}"]));

  // Numbers.
  const number = (n) => new Intl.NumberFormat(language).formatToParts(n);
  const find = (n, type) => number(n).find((p) => p.type === type)?.value;
  out["number.group"] = find(12345, "group");
  out["number.decimal"] = find(1.5, "decimal");
  // Some languages put an invisible mark before it, which keeps it at the left of the number.
  out["number.minus"] = number(-1).filter((p) => p.type !== "integer").map((p) => p.value).join("");
  // Such as 1,23,45,678 in India.
  if (number(12345678).filter((p) => p.type === "group").length === 3) out["number.pairs"] = "true";
  const zero = new Intl.NumberFormat(language).format(0);
  if (zero !== "0") out["digits"] = zero;
  // Thailand counts the years from the death of Buddha.
  const year = Number(parts({ year: y }, day(0)).find((p) => p.type === "year").value);
  if (persian) out["calendar"] = "persian";
  else if (year !== 2026) out["year.shift"] = String(year - 2026);
  // Some languages only group numbers from five digits on.
  out["number.from"] = find(1234, "group") ? "4" : "5";
  out["half_days"] = String(new Date("January 1, 2023 22:00:00").toLocaleString(language).includes("10"));
  const locale = new Intl.Locale(language);
  out["first_weekday"] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"][(locale.getWeekInfo?.() ?? locale.weekInfo).firstDay - 1];

  for (const [name, list] of Object.entries(lists)) out[`names.${name}`] = list.join("|");
  return out;
}

const english = build("en");
for (const language of LANGUAGES) {
  const texts = language === "en" ? english : build(language);
  if (language !== "en") for (const key of Object.keys(texts)) if (key in KEYS && texts[key] === english[key]) delete texts[key];
  const lines = Object.keys(texts).sort((a, b) => (a < b ? -1 : 1)).map((key) => `${key} ${texts[key]}\n`);
  // The bundled fonts have the usual forms of these characters.
  const written = lines.join("").replaceAll("\u200b", "").replaceAll("⋅", "·").replaceAll("ʼ", "’");
  writeFileSync(join(here, `${language}.txt`), written);
}
for (const problem of problems) console.log(...problem);
console.log(LANGUAGES.length, "languages");
