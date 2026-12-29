//! Names, states and icons as Home Assistant shows them.

use crate::color::is_timestamp_domain;
use crate::locale::{Locale, Order};
use crate::store::{Entity, Store};
use chrono::{DateTime, Datelike, Local, NaiveDate, NaiveDateTime, NaiveTime};
use serde_json::Value;

/// Lines of a name and a code point, sorted by name.
static GLYPHS: &str = include_str!("../assets/mdi-codepoints.txt");

/// Searches the list where it is, so that no table takes memory.
fn code_point(name: &str) -> Option<char> {
    let (mut low, mut high) = (0, GLYPHS.len());
    while low < high {
        let middle = (low + high) / 2;
        let start = GLYPHS[..middle].rfind('\n').map_or(0, |i| i + 1);
        let end = GLYPHS[middle..].find('\n').map_or(GLYPHS.len(), |i| middle + i);
        let (found, code) = GLYPHS[start..end].split_once(' ')?;
        match name.cmp(found) {
            std::cmp::Ordering::Equal => return char::from_u32(u32::from_str_radix(code, 16).ok()?),
            std::cmp::Ordering::Less => high = start,
            std::cmp::Ordering::Greater => low = end + 1,
        }
    }
    None
}

/// The character of an `mdi:` icon in the bundled icon font.
pub fn glyph(icon: &str) -> String {
    icon.strip_prefix("mdi:")
        .and_then(code_point)
        .or_else(|| code_point("bookmark"))
        .map(String::from)
        .unwrap_or_default()
}

pub fn is_german(store: &Store) -> bool {
    store.locale.german()
}

/// The few texts Home Assistant keeps in its frontend and does not send.
pub fn text(store: &Store, key: &'static str) -> &'static str {
    let de = is_german(store);
    match key {
        "unavailable" if de => "Nicht verfügbar",
        "unavailable" => "Unavailable",
        "unknown" if de => "Unbekannt",
        "unknown" => "Unknown",
        "error" if de => "Fehler",
        "error" => "Error",
        "not_found" if de => "Entität nicht gefunden",
        "not_found" => "Entity not found",
        "empty_value" if de => "(leerer Wert)",
        "empty_value" => "(empty value)",
        "area_not_found" if de => "Bereich nicht gefunden.",
        "area_not_found" => "Area not found.",
        "no_menu" if de => "Ein Seitenmenü gibt es hier nicht",
        "no_menu" => "There is no side menu here",
        "no_search" if de => "Eine Suche gibt es hier nicht",
        "no_search" => "There is no search here",
        "no_media_browser" if de => "Der Medienbrowser ist hier noch nicht verfügbar",
        "no_media_browser" => "The media browser is not available here yet",
        "todo_add" if de => "Eintrag hinzufügen",
        "todo_add" => "Add item",
        "todo_open" if de => "Aktiv",
        "todo_open" => "Active",
        "todo_done" if de => "Erledigt",
        "todo_done" => "Completed",
        "todo_no_status" if de => "Kein Status",
        "todo_no_status" => "No status",
        "todo_empty" if de => "Du hast keine Aufgaben!",
        "todo_empty" => "You have no to-do items!",
        "todo_clear" if de => "Erledigte Einträge entfernen",
        "todo_clear" => "Remove completed items",
        "todo_reorder" if de => "Einträge neu anordnen",
        "todo_reorder" => "Reorder items",
        "todo_reorder_end" if de => "Modus zum Neuanordnen beenden",
        "todo_reorder_end" => "Exit reorder mode",
        "no_forecast" if de => "Keine Vorhersagedaten verfügbar",
        "no_forecast" => "No forecast data available",
        "set_date" if de => "Datum einstellen",
        "set_date" => "Set date",
        "event.add" if de => "Termin hinzufügen",
        "event.add" => "Add event",
        "event.edit" if de => "Termin bearbeiten",
        "event.edit" => "Edit event",
        "event.save" if de => "Termin speichern",
        "event.save" => "Save event",
        "event.delete" if de => "Termin löschen",
        "event.delete" => "Delete event",
        "event.update" if de => "Termin aktualisieren",
        "event.update" => "Update event",
        "event.title" if de => "Titel",
        "event.title" => "Summary",
        "event.location" if de => "Ort",
        "event.location" => "Location",
        "event.calendar" if de => "Kalender",
        "event.calendar" => "Calendar",
        "event.all_day" if de => "Ganztägig",
        "event.all_day" => "All day",
        "event.start" if de => "Beginn:",
        "event.start" => "Start:",
        "event.end" if de => "Ende:",
        "event.end" => "End:",
        "event.adjusted" if de => "Das Terminende wurde angepasst, um eine negative Dauer zu vermeiden",
        "event.adjusted" => "Event end was adjusted to prevent negative duration",
        "event.duration" if de => "Die Dauer des Termins ist ungültig. Bitte überprüfe Beginn- und Enddatum.",
        "event.duration" => "The duration of the event is not valid. Please check start and end date.",
        "event.delete_one" if de => "Möchtest du diesen Termin löschen?",
        "event.delete_one" => "Do you want to delete this event?",
        "event.delete_which" if de => "Welche Termine möchtest du löschen?",
        "event.delete_which" => "Which events do you want to delete?",
        "event.update_which" if de => "Welche Termine möchtest du aktualisieren?",
        "event.update_which" => "Which events do you want to update?",
        "event.confirm" if de => "Aktualisieren",
        "event.confirm" => "Update",
        "event.this" if de => "Nur diesen Termin",
        "event.this" => "Only this event",
        "event.future" if de => "Diesen und alle zukünftigen Termine",
        "event.future" => "This and all future events",
        "repeat" if de => "Wiederholen",
        "repeat" => "Repeat",
        "repeat.none" if de => "Keine Wiederholung",
        "repeat.none" => "No repeat",
        "repeat.yearly" if de => "Jährlich",
        "repeat.yearly" => "Yearly",
        "repeat.monthly" if de => "Monatlich",
        "repeat.monthly" => "Monthly",
        "repeat.weekly" if de => "Wöchentlich",
        "repeat.weekly" => "Weekly",
        "repeat.daily" if de => "Täglich",
        "repeat.daily" => "Daily",
        "repeat.interval" if de => "Wiederholungsintervall",
        "repeat.interval" => "Repeat interval",
        "repeat.months" if de => "Monate",
        "repeat.months" => "months",
        "repeat.weeks" if de => "Wochen",
        "repeat.weeks" => "weeks",
        "repeat.days" if de => "Tage",
        "repeat.days" => "days",
        "repeat.on" if de => "Monatlich wiederholen",
        "repeat.on" => "Repeat monthly",
        "repeat.end" if de => "Ende",
        "repeat.end" => "End",
        "repeat.never" if de => "Nie",
        "repeat.never" => "Never",
        "repeat.after" if de => "Nach",
        "repeat.after" => "After",
        "repeat.until" if de => "Am",
        "repeat.until" => "On",
        "repeat.count" if de => "Ende nach",
        "repeat.count" => "End after",
        "repeat.times" if de => "Terminen",
        "repeat.times" => "occurrences",
        "repeat.last" if de => "Ende am",
        "repeat.last" => "End on",
        "delete" if de => "Löschen",
        "delete" => "Delete",
        "task.edit" if de => "Eintrag bearbeiten",
        "task.edit" => "Edit item",
        "task.name" if de => "Name der Aufgabe",
        "task.name" => "Task name",
        "task.description" if de => "Beschreibung",
        "task.description" => "Description",
        "task.markdown" if de => "Unterstützt Markdown",
        "task.markdown" => "Supports Markdown",
        "task.due" if de => "Fälligkeitsdatum:",
        "task.due" => "Due date:",
        "task.save" if de => "Eintrag speichern",
        "task.save" => "Save item",
        "task.delete" if de => "Eintrag löschen",
        "task.delete" => "Delete item",
        "task.question" if de => "Möchtest du diesen Eintrag löschen?",
        "task.question" => "Do you want to delete this item?",
        "task.required" if de => "Nicht alle Pflichtfelder sind ausgefüllt",
        "task.required" => "Not all required fields are filled in",
        "task.pick" if de => "Datum auswählen",
        "task.pick" => "Select date",
        "no_join" if de => "Player können hier noch nicht gruppiert werden",
        "no_join" => "Players cannot be grouped here yet",
        "overview" if de => "Übersicht",
        "overview" => "Overview",
        "choose_dashboard" if de => "Dashboard auswählen",
        "choose_dashboard" => "Choose a dashboard",
        "not_saved" if de => "Dieses Dashboard wird von Home Assistant automatisch erzeugt oder existiert nicht und kann hier nicht angezeigt werden.",
        "not_saved" => "This dashboard is generated by Home Assistant or does not exist, so it cannot be shown here.",
        "no_dashboards" if de => "Es gibt noch kein gespeichertes Dashboard. Lege in Home Assistant unter Einstellungen > Dashboards eines an und füge Karten hinzu. Es erscheint dann hier.",
        "no_dashboards" => "There is no saved dashboard yet. Create one in Home Assistant under Settings > Dashboards and add cards. It will then appear here.",
        "open_at_start" if de => "Immer damit starten: in der Konfiguration unter [display] setzen:",
        "open_at_start" => "To always start with it, set this in the configuration under [display]:",
        "not_a_number" if de => "Kein Zahlenwert",
        "not_a_number" => "Not a number",
        "target" if de => "Ziel",
        "target" => "Target",
        "day" if de => "Tag",
        "day" => "Day",
        "night" if de => "Nacht",
        "night" => "Night",
        "high" if de => "hoch",
        "high" => "high",
        "low" if de => "niedrig",
        "low" => "low",
        "current_temperature" if de => "{name} Ist-Temperatur",
        "current_temperature" => "{name} current temperature",
        "target_temperature" if de => "{name} Soll-Temperatur",
        "target_temperature" => "{name} target temperature",
        "target_temperature_mode" if de => "{name} Soll-Temperatur {mode}",
        "target_temperature_mode" => "{name} target temperature {mode}",
        "current_humidity" if de => "Ist-Luftfeuchtigkeit von {name}",
        "current_humidity" => "{name} current humidity",
        "target_humidity" if de => "Soll-Luftfeuchtigkeit von {name}",
        "target_humidity" => "{name} target humidity",
        "loading_history" if de => "Zustandsverlauf wird geladen …",
        "loading_history" => "Loading state history…",
        "source_history" if de => "Quelle: Verlauf",
        "source_history" => "Source: History",
        "source_stats" if de => "Quelle: Langzeitstatistik",
        "source_stats" => "Source: Long term statistics",
        "no_history" if de => "Kein Zustandsverlauf gefunden.",
        "no_history" => "No state history found.",
        "loading_statistics" if de => "Statistiken werden geladen …",
        "loading_statistics" => "Loading statistics…",
        "no_statistics" if de => "Keine Statistik gefunden.",
        "no_statistics" => "No statistics found.",
        "statistic.min" if de => "Minimum",
        "statistic.min" => "min",
        "statistic.max" if de => "Maximum",
        "statistic.max" => "max",
        "statistic.mean" if de => "Mittel",
        "statistic.mean" => "mean",
        "statistic.state" if de => "Zustand",
        "statistic.state" => "state",
        "statistic.sum" if de => "Summe",
        "statistic.sum" => "sum",
        "statistic.change" if de => "Änderung",
        "statistic.change" => "change",
        "image_failed" if de => "Bild kann nicht geladen werden",
        "image_failed" => "The image cannot be loaded",
        "badge.unknown" if de => "Unbek.",
        "badge.unknown" => "Unk",
        "badge.unavailable" if de => "N. v.",
        "badge.unavailable" => "Unavai",
        "badge.home" if de => "Zuhause",
        "badge.home" => "Home",
        "badge.not_home" if de => "Abwesend",
        "badge.not_home" => "Away",
        "badge.disarmed" if de => "Deaktiv.",
        "badge.disarmed" => "Disarm",
        "badge.armed" if de => "Aktiv",
        "badge.armed" => "Armed",
        "badge.pending" if de => "Anst.",
        "badge.pending" => "Pend",
        "badge.arming" if de => "Aktiv.",
        "badge.arming" => "Arming",
        "badge.disarming" if de => "Deaktiv.",
        "badge.disarming" => "Disarm",
        "badge.triggered" if de => "Ausgel.",
        "badge.triggered" => "Trig",
        "cancel" if de => "Abbrechen",
        "cancel" => "Cancel",
        "currently" if de => "Ist",
        "currently" => "Currently",
        "press" if de => "Drücken",
        "press" => "Press",
        "activate" if de => "Aktivieren",
        "activate" => "Activate",
        "run" if de => "Ausführen",
        "run" => "Run",
        "lock" if de => "Verriegeln",
        "lock" => "Lock",
        "unlock" if de => "Entriegeln",
        "unlock" => "Unlock",
        "installing" if de => "Wird installiert",
        "installing" => "Installing",
        "preparing" if de => "Wird vorbereitet",
        "preparing" => "Preparing",
        "effect" if de => "Effekt",
        "effect" => "Effect",
        "source" if de => "Quelle",
        "source" => "Source",
        "sound_mode" if de => "Sound-Modus",
        "sound_mode" => "Sound mode",
        "presets" if de => "Voreinstellungen",
        "presets" => "Presets",
        "second" if de => "Sekunde",
        "seconds" if de => "Sekunden",
        "door_open" if de => "Tür öffnen",
        "door_open" => "Open door",
        "door_confirm" if de => "Wirklich öffnen?",
        "door_confirm" => "Really open?",
        "door_done" if de => "Fertig",
        "door_done" => "Done",
        "open" if de => "Öffnen",
        "open" => "Open",
        "arm" if de => "Aktivieren",
        "arm" => "Arm",
        "disarm" if de => "Deaktivieren",
        "disarm" => "Disarm",
        "arm_home" if de => "Aktivieren (Zuhause)",
        "arm_home" => "Arm home",
        "arm_away" if de => "Aktivieren (Abwesend)",
        "arm_away" => "Arm away",
        "arm_night" if de => "Aktivieren (Nacht)",
        "arm_night" => "Arm night",
        "arm_vacation" if de => "Aktivieren (Urlaub)",
        "arm_vacation" => "Arm vacation",
        "arm_custom_bypass" if de => "Aktivieren (Mit Bypass)",
        "arm_custom_bypass" => "Custom bypass",
        "today" if de => "Heute",
        "today" => "Today",
        "all_day" if de => "Ganztägig",
        "all_day" => "All-day",
        "no_events" if de => "Keine Ereignisse anzuzeigen",
        "no_events" => "No events to display",
        "events_failed" if de => "Termine konnten nicht abgerufen werden",
        "events_failed" => "Could not retrieve events for calendars",
        "tentative" if de => "Vorläufig",
        "tentative" => "Tentative",
        "confirm" if de => "Möchtest du diese Aktion wirklich ausführen?",
        "confirm" => "Are you sure you want to run this action?",
        "energy.yesterday" if de => "Gestern",
        "energy.yesterday" => "Yesterday",
        "energy.this_week" if de => "Diese Woche",
        "energy.this_week" => "This week",
        "energy.this_month" if de => "Dieser Monat",
        "energy.this_month" => "This month",
        "energy.this_quarter" if de => "Dieses Quartal",
        "energy.this_quarter" => "This quarter",
        "energy.this_year" if de => "Dieses Jahr",
        "energy.this_year" => "This year",
        "energy.last_7" if de => "Letzte 7 Tage",
        "energy.last_7" => "Last 7 days",
        "energy.last_30" if de => "Letzte 30 Tage",
        "energy.last_30" => "Last 30 days",
        "energy.last_365" if de => "Letzte 365 Tage",
        "energy.last_365" => "Last 365 days",
        "energy.last_12_months" if de => "Letzte 12 Monate",
        "energy.last_12_months" => "Last 12 months",
        "energy.select" if de => "Auswählen",
        "energy.select" => "Select",
        "energy.now" if de => "Jetzt",
        "energy.now" => "Now",
        "energy.next" if de => "Vor",
        "energy.next" => "Next",
        "energy.previous" if de => "Zurück",
        "energy.previous" => "Previous",
        "energy.combine" if de => "Quellen zusammenführen",
        "energy.combine" => "Combine sources",
        "energy.loading" if de => "Wird geladen …",
        "energy.loading" => "Loading…",
        "energy.no_data" if de => "Es sind keine Daten zum Anzeigen vorhanden. Es kann bis zu 2 Stunden dauern, bis neue Daten eintreffen, nachdem du dein Energie-Dashboard konfiguriert hast.",
        "energy.no_data" => "There is no data to show. It can take up to 2 hours for new data to arrive after you configure your energy dashboard.",
        "energy.no_data_period" if de => "Für diesen Zeitraum liegen keine Daten vor.",
        "energy.no_data_period" => "There is no data for this period.",
        "energy.solar" if de => "PV",
        "energy.solar" => "Solar",
        "energy.battery" if de => "Batterie",
        "energy.battery" => "Battery",
        "energy.grid" if de => "Netz",
        "energy.grid" => "Grid",
        "energy.gas" => "Gas",
        "energy.water" if de => "Wasser",
        "energy.water" => "Water",
        "energy.low_carbon" if de => "CO₂-neutral",
        "energy.low_carbon" => "Low-carbon",
        "energy.go_to_dashboard" if de => "Energie-Dashboard aufrufen",
        "energy.go_to_dashboard" => "Go to the energy dashboard",
        "energy.carbon" if de => "Verbrauch von CO₂-neutralem Strom",
        "energy.carbon" => "Low-carbon electricity consumed",
        "energy.carbon_unknown" if de => "Verbrauch von CO₂-neutralem Strom konnte nicht berechnet werden",
        "energy.carbon_unknown" => "Consumed low-carbon electricity couldn't be calculated",
        "energy.carbon_info" if de => "Diese Karte zeigt an, wie viel des von deinem Zuhause verbrauchten Stroms durch nicht-fossile Brennstoffe wie Sonne, Wind und Kernenergie erzeugt wurde. Je höher, desto besser!",
        "energy.carbon_info" => "This card indicates how much of the electricity consumed by your home was generated using non-fossil fuels like solar, wind, and nuclear. The higher, the better!",
        "energy.sufficiency" if de => "Autarkiegrad",
        "energy.sufficiency" => "Self-sufficiency",
        "energy.sufficiency_unknown" if de => "Der Autarkiegrad konnte nicht berechnet werden",
        "energy.sufficiency_unknown" => "Self-sufficiency couldn't be calculated",
        "energy.sufficiency_info" if de => "Diese Karte gibt an, wie viel des von deinem Zuhause verbrauchten Stroms aus eigenen Quellen stammt (wie PV-Modulen oder Batterien).",
        "energy.sufficiency_info" => "This card indicates how much of the electricity consumed by your home came from on-site sources (such as solar panels or batteries).",
        "energy.solar_used" if de => "PV-Eigenverbrauch",
        "energy.solar_used" => "Self-consumed solar energy",
        "energy.solar_used_unknown" if de => "PV-Eigenverbrauch konnte nicht berechnet werden",
        "energy.solar_used_unknown" => "Self-consumed solar energy couldn't be calculated",
        "energy.no_solar" if de => "Du hast keine Energie per PV erzeugt",
        "energy.no_solar" => "You have not produced any solar energy",
        "energy.solar_used_info" if de => "Diese Karte zeigt an, wie viel deiner PV-Erzeugung von deinem Zuhause genutzt wurde, anstatt sie ins Netz einzuspeisen.",
        "energy.solar_used_info" => "This card indicates how much of the solar energy you produced was used by your home instead of being exported to the grid.",
        "energy.net_from_grid" if de => "Netto vom Netz bezogen",
        "energy.net_from_grid" => "Net imported from the grid",
        "energy.net_to_grid" if de => "Netto ins Netz eingespeist",
        "energy.net_to_grid" => "Net exported to the grid",
        "energy.neutral_info" if de => "Diese Karte zeigt deine Netzenergienutzung an.",
        "energy.neutral_info" => "This card indicates your grid energy usage.",
        "energy.source" if de => "Quelle",
        "energy.source" => "Source",
        "energy.energy" if de => "Energie",
        "energy.energy" => "Energy",
        "energy.cost" if de => "Kosten",
        "energy.cost" => "Cost",
        "energy.solar_total" if de => "PV gesamt",
        "energy.solar_total" => "Solar total",
        "energy.battery_total" if de => "Batterie gesamt",
        "energy.battery_total" => "Battery total",
        "energy.grid_total" if de => "Netz gesamt",
        "energy.grid_total" => "Grid total",
        "energy.gas_total" if de => "Gas gesamt",
        "energy.gas_total" => "Gas total",
        "energy.water_total" if de => "Wasser gesamt",
        "energy.water_total" => "Water total",
        "energy.total_costs" if de => "Gesamtkosten",
        "energy.total_costs" => "Total costs",
        "energy.charged" if de => "{name}-Aufladung",
        "energy.charged" => "{name} charged",
        "energy.discharged" if de => "{name}-Entladung",
        "energy.discharged" => "{name} discharged",
        "energy.imported" if de => "{name}-Bezug",
        "energy.imported" => "{name} imported",
        "energy.exported" if de => "{name}-Einspeisung",
        "energy.exported" => "{name} exported",
        "energy.consumed" if de => "{name}-Verbrauch",
        "energy.consumed" => "{name} consumed",
        "energy.usage" if de => "Energie",
        "energy.usage" => "Energy",
        "energy.total_used" if de => "{num} gesamt",
        "energy.total_used" => "Total {num}",
        "energy.total_produced" if de => "{num} Gesamterzeugung",
        "energy.total_produced" => "Total produced {num}",
        "energy.production" if de => "Erzeugung {name}",
        "energy.production" => "Production {name}",
        "energy.forecast" if de => "Vorhersage {name}",
        "energy.forecast" => "Forecast {name}",
        "more.logbook" if de => "Aktivität",
        "more.logbook" => "Activity",
        "yesterday" if de => "Gestern",
        "yesterday" => "Yesterday",
        "log.empty" if de => "Keine Aktivität gefunden.",
        "log.empty" => "No activity found.",
        "log.device_gone" if de => "Ein von dieser Karte verwendetes Gerät existiert nicht mehr.",
        "log.device_gone" => "A device used by this card no longer exists.",
        "log.devices_gone" if de => "{count} von dieser Karte verwendete Geräte existieren nicht mehr.",
        "log.devices_gone" => "{count} devices used by this card no longer exist.",
        "log.no_target" if de => "Diese Karte hat keine Entitäten",
        "log.no_target" => "This card has no entities",
        "log.not_loaded" if de => "Die logbook-Integration ist nicht geladen",
        "log.not_loaded" => "The logbook integration is not loaded",
        "log.triggered" if de => "Ausgelöst",
        "log.triggered" => "Triggered",
        "log.ran" if de => "Ausgeführt",
        "log.ran" => "Ran",
        "log.event_detected" if de => "Ereignis erkannt",
        "log.event_detected" => "Event detected",
        "log.pressed" if de => "Gedrückt",
        "log.pressed" => "Pressed",
        "log.activated" if de => "Aktiviert",
        "log.activated" => "Activated",
        "log.scanned" if de => "Gescannt",
        "log.scanned" => "Scanned",
        "log.updated" if de => "Aktualisiert",
        "log.updated" => "Updated",
        "log.sent" if de => "Gesendet",
        "log.sent" => "Sent",
        "log.detected" if de => "Erkannt",
        "log.detected" => "Detected",
        "log.transcribed" if de => "Transkribiert",
        "log.transcribed" => "Transcribed",
        "log.spoke" if de => "Gesprochen",
        "log.spoke" => "Spoke",
        "log.responded" if de => "Geantwortet",
        "log.responded" => "Responded",
        "log.command_sent" if de => "Befehl gesendet",
        "log.command_sent" => "Command sent",
        "log.by" if de => "Durch {name}",
        "log.by" => "By {name}",
        "log.by_automation" if de => "Durch Automation: {name}",
        "log.by_automation" => "By automation: {name}",
        "log.by_script" if de => "Durch Skript: {name}",
        "log.by_script" => "By script: {name}",
        "log.by_state" if de => "Durch Zustandsänderung: {name}",
        "log.by_state" => "By state change: {name}",
        "log.via" if de => "Über {name}",
        "log.via" => "Via {name}",
        "log.scheduled" if de => "Geplant",
        "log.scheduled" => "Scheduled",
        "log.starting" if de => "Home Assistant wird gestartet",
        "log.starting" => "Home Assistant starting",
        "log.stopping" if de => "Home Assistant wird gestoppt",
        "log.stopping" => "Home Assistant stopping",
        "log.manual_event" if de => "Manuelles Ereignis empfangen",
        "log.manual_event" => "Manual event received",
        "log.no_cause" if de => "Für diese Aktivität wurde kein Grund festgehalten.",
        "log.no_cause" => "No cause was recorded for this activity.",
        "last_triggered" if de => "Zuletzt ausgelöst",
        "last_triggered" => "Last triggered",
        "never" if de => "Niemals",
        "never" => "Never",
        "automation.trigger" if de => "Aktionen ausführen",
        "automation.trigger" => "Run actions",
        "counter.increment" if de => "Erhöhen",
        "counter.increment" => "Increment",
        "counter.decrement" if de => "Verringern",
        "counter.decrement" => "Decrement",
        "counter.reset" if de => "Zurücksetzen",
        "counter.reset" => "Reset",
        "sun.rising" if de => "Aufgang",
        "sun.rising" => "Rising",
        "sun.setting" if de => "Untergang",
        "sun.setting" => "Setting",
        "sun.elevation" => "Elevation",
        "sun.azimuth" if de => "Azimut",
        "sun.azimuth" => "Azimuth",
        "remote.activity" if de => "Aktuelle Aktivität",
        "remote.activity" => "Current activity",
        "calendar.upcoming" if de => "Anstehende Termine",
        "calendar.upcoming" => "Upcoming events",
        "calendar.none" if de => "Keine Termine in den nächsten 7 Tagen",
        "calendar.none" => "No events in the next 7 days",
        "calendar.failed" if de => "Die Termine für diesen Kalender konnten nicht geladen werden",
        "calendar.failed" => "Could not load events for this calendar",
        "tomorrow" if de => "Morgen",
        "tomorrow" => "Tomorrow",
        "cancel_all" if de => "Alle abbrechen",
        "cancel_all" => "Cancel all",
        "script.idle" if de => "Untätig",
        "script.idle" => "Idle",
        "script.running" if de => "Wird ausgeführt …",
        "script.running" => "Running…",
        "script.parallel" if de => "{active} werden ausgeführt …",
        "script.parallel" => "{active} running…",
        "script.queued" if de => "{queued} in der Warteschlange",
        "script.queued" => "{queued} queued",
        "timer.start" if de => "Starten",
        "timer.start" => "Start",
        "timer.set" if de => "Stellen",
        "timer.set" => "Set",
        "timer.pause" if de => "Pausieren",
        "timer.pause" => "Pause",
        "timer.finish" if de => "Beenden",
        "timer.finish" => "Finish",
        "update.announcement" if de => "Versionshinweise lesen",
        "update.announcement" => "Read release announcement",
        "update.backup" if de => "Backup erstellen",
        "update.backup" => "Create backup",
        "update.keep_backup" if de => "Backup der letzten Version behalten",
        "update.keep_backup" => "Keep backup of the last version",
        "update.restore" if de => "Zur einfachen Wiederherstellung von Version {version}",
        "update.restore" => "For easily restoring to version {version}",
        "update.install" if de => "Aktualisieren",
        "update.install" => "Update",
        "update.skip" if de => "Überspringen",
        "update.skip" => "Skip",
        "update.clear" if de => "Nicht überspringen",
        "update.clear" => "Clear skipped",
        "update.automatic" if de => "Für dieses Element wurden automatische Updates aktiviert; das Überspringen ist daher nicht möglich. Du kannst dieses Update entweder jetzt installieren oder warten, bis Home Assistant es automatisch durchführt.",
        "update.automatic" => "Automatic updates for this item have been enabled; skipping it is, therefore, unavailable. You can either install this update now or wait for Home Assistant to do it automatically.",
        "no_websites" if de => "Webseiten lassen sich hier nicht öffnen",
        "no_websites" => "Websites cannot be opened here",
        "more.history" if de => "Verlauf",
        "more.history" => "History",
        "none" if de => "Kein",
        "none" => "None",
        "more.details" => "Details",
        "more.entity" if de => "Entität",
        "more.entity" => "Entity",
        "more.state" if de => "Zustand",
        "more.state" => "State",
        "more.last_changed" if de => "Letzte Änderung",
        "more.last_changed" => "Last changed",
        "more.last_updated" if de => "Letzte Aktualisierung",
        "more.last_updated" => "Last updated",
        "more.attributes" if de => "Attribute",
        "more.attributes" => "Attributes",
        "more.aggregate" if de => "5-Minuten-Aggregation",
        "more.aggregate" => "5-minute aggregated",
        "duration" if de => "Dauer",
        "duration" => "Duration",
        "energy.sum" if de => "Gesamt",
        "energy.sum" => "Total",
        "energy.balance" if de => "Netzenergiebilanz",
        "energy.balance" => "Grid energy balance",
        "energy.all_imported" if de => "Gesamtbezug: {value} kWh",
        "energy.all_imported" => "Total energy imported: {value} kWh",
        "energy.all_exported" if de => "Gesamteinspeisung: {value} kWh",
        "energy.all_exported" => "Total energy exported: {value} kWh",
        "energy.net_imported" if de => "Nettobezug: {value} kWh",
        "energy.net_imported" => "Net energy imported: {value} kWh",
        "energy.net_exported" if de => "Nettoeinspeisung: {value} kWh",
        "energy.net_exported" => "Net energy exported: {value} kWh",
        "energy.power_used" if de => "Verbrauch",
        "energy.power_used" => "Consumption",
        "energy.over_reported" if de => "Übererfasster Verbrauch",
        "energy.over_reported" => "Over-reported consumption",
        "energy.other_devices" if de => "{count} weitere Geräte",
        "energy.other_devices" => "{count} other devices",
        "energy.untracked_use" if de => "Nicht erfasster Verbrauch",
        "energy.untracked_use" => "Untracked consumption",
        "energy.other" if de => "Andere",
        "energy.other" => "Other",
        "energy.untracked" if de => "nicht erfasst",
        "energy.untracked" => "untracked",
        "legend.more" if de => "Mehr",
        "legend.more" => "More",
        "legend.less" if de => "Weniger",
        "legend.less" => "Less",
        "distribution.domains" if de => "Alle Entitäten müssen aus derselben Domain stammen. Gefunden:",
        "distribution.domains" => "All entities must be from the same domain. Found:",
        "distribution.classes" if de => "Alle Entitäten müssen derselben Geräteklasse angehören. Gefunden:",
        "distribution.classes" => "All entities must have the same device class. Found:",
        "distribution.no_data" if de => "Keine Daten zum Anzeigen. Alle Entitäten sind versteckt oder haben den Wert Null.",
        "distribution.no_data" => "No data to display. All entities are hidden or have zero values.",
        "distribution.empty" if de => "Füge Entitäten hinzu, die im Verteilungsdiagramm angezeigt werden sollen.",
        "distribution.empty" => "Add entities to display in the distribution chart",
        other => other,
    }
}

pub fn name(entity: &Entity, configured: &Value) -> String {
    if let Some(name) = configured.as_str() {
        return name.to_string();
    }
    entity
        .attr_str("friendly_name")
        .map(str::to_string)
        .unwrap_or_else(|| {
            entity.id.split_once('.').map_or("", |(_, object)| object).replace('_', " ")
        })
}

pub fn number(value: &str, precision: Option<usize>, locale: &Locale) -> String {
    let Ok(parsed) = value.trim().parse::<f64>() else {
        return value.to_string();
    };
    if !parsed.is_finite() {
        return value.to_string();
    }
    let own = value.trim().split_once('.').map_or(0, |(_, d)| d.len()).min(20);
    let digits = precision.unwrap_or(own);
    // Halves are rounded away from zero, as in a browser.
    let size = if digits < own { parsed.abs().next_up() } else { parsed.abs() };
    let plain = format!("{size:.digits$}");
    let (whole, fraction) = plain.split_once('.').unwrap_or((&plain, ""));
    let (group, decimal) = (locale.group, locale.decimal);
    let mut out = String::new();
    if parsed < 0.0 && plain.bytes().any(|b| (b'1'..=b'9').contains(&b)) {
        out.push('-');
    }
    for (index, digit) in whole.chars().enumerate() {
        if index > 0 && (whole.len() - index).is_multiple_of(3) {
            out.push_str(group);
        }
        out.push(digit);
    }
    if !fraction.is_empty() {
        out.push_str(decimal);
        out.push_str(fraction);
    }
    out
}

/// A number with at least `min` and at most `max` decimals.
pub fn rounded(value: f64, min: usize, max: usize, locale: &Locale) -> String {
    // Halves are rounded away from zero, as in a browser.
    let value = if value > 0.0 { value.next_up() } else if value < 0.0 { value.next_down() } else { value };
    let mut text = format!("{value:.max$}");
    if let Some((_, decimals)) = text.split_once('.') {
        let spare = decimals.len() - min.min(decimals.len());
        let zeros = decimals.bytes().rev().take_while(|b| *b == b'0').count().min(spare);
        text.truncate(text.len() - zeros);
    }
    number(text.trim_end_matches('.'), None, locale)
}

pub fn weekday(store: &Store, day: chrono::Weekday) -> String {
    const DE: [&str; 7] = ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"];
    if is_german(store) { DE[day.num_days_from_monday() as usize].into() } else { day.to_string() }
}

/// Time of day, with 12 or 24 hours.
pub fn time(store: &Store, at: &DateTime<Local>) -> String {
    time_of_day(store, at.time())
}

pub fn time_with_seconds(store: &Store, at: &DateTime<Local>) -> String {
    let short = store.locale.german() || store.locale.british();
    let format = match store.locale.half_days {
        true => half_day(store, "%-I:%M:%S %p", "%-I:%M:%S %P"),
        false if short => "%-H:%M:%S",
        false => "%H:%M:%S",
    };
    at.format(format).to_string()
}

fn time_of_day(store: &Store, time: NaiveTime) -> String {
    // Only some languages leave out the zero in "08:05".
    let short = store.locale.german() || store.locale.british();
    if short && !store.locale.half_days { time.format("%-H:%M").to_string() } else { clock_time(store, time) }
}

/// Time of day with hours of the same width, unless there are 12 of them.
pub fn clock_time(store: &Store, time: NaiveTime) -> String {
    time.format(if store.locale.half_days { half_day(store, "%-I:%M %p", "%-I:%M %P") } else { "%H:%M" }).to_string()
}

/// British English writes "am" and "pm" in small letters.
fn half_day(store: &Store, large: &'static str, small: &'static str) -> &'static str {
    if store.locale.british() { small } else { large }
}

/// Only the hour, such as "8 AM".
pub fn hour(store: &Store, time: NaiveTime) -> String {
    let format = match store.locale.half_days {
        true => half_day(store, "%-I %p", "%-I %P"),
        false if store.locale.german() => "%H Uhr",
        false => "%H",
    };
    time.format(format).to_string()
}

/// The same with seconds.
pub fn exact_time(store: &Store, at: &DateTime<Local>) -> String {
    at.format(if store.locale.half_days { half_day(store, "%-I:%M:%S %p", "%-I:%M:%S %P") } else { "%H:%M:%S" }).to_string()
}

pub fn exact_date_time(store: &Store, at: &DateTime<Local>) -> String {
    let at_time = if is_german(store) { "um" } else { "at" };
    format!("{} {at_time} {}", long_date(store, at.date_naive()), exact_time(store, at))
}

pub fn short_date(store: &Store, at: &DateTime<Local>) -> String {
    if is_german(store) {
        format!("{}. {}", at.day(), SHORT_MONTHS_DE[at.month0() as usize])
    } else {
        at.format(if store.locale.british() { "%-d %b" } else { "%b %-d" }).to_string()
    }
}

/// Only of digits.
pub fn numeric_date(store: &Store, day: NaiveDate) -> String {
    let locale = &store.locale;
    // The profile only changes the order. How it is written stays that of the language.
    let ([d, m], mark, usual) = match () {
        () if locale.german() => (["%-d", "%-m"], ".", Order::Dmy),
        () if locale.british() => (["%d", "%m"], "/", Order::Dmy),
        () => (["%-d", "%-m"], "/", Order::Mdy),
    };
    let parts = match locale.order.unwrap_or(usual) {
        Order::Dmy => [d, m, "%Y"],
        Order::Mdy => [m, d, "%Y"],
        Order::Ymd => ["%Y", m, d],
    };
    day.format(&parts.join(mark)).to_string()
}

/// With a short month.
pub fn medium_date(store: &Store, day: NaiveDate) -> String {
    let month = short_month(store, day);
    if is_german(store) {
        format!("{}. {month} {}", day.day(), day.year())
    } else if store.locale.british() {
        format!("{} {month} {}", day.day(), day.year())
    } else {
        format!("{month} {}, {}", day.day(), day.year())
    }
}

const MONTHS_DE: [&str; 12] = [
    "Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August", "September", "Oktober", "November", "Dezember",
];

const SHORT_MONTHS_DE: [&str; 12] =
    ["Jan.", "Feb.", "März", "Apr.", "Mai", "Juni", "Juli", "Aug.", "Sept.", "Okt.", "Nov.", "Dez."];

pub fn month_name(store: &Store, day: NaiveDate) -> String {
    if is_german(store) { MONTHS_DE[day.month0() as usize].into() } else { day.format("%B").to_string() }
}

pub fn short_month(store: &Store, day: NaiveDate) -> String {
    if is_german(store) { SHORT_MONTHS_DE[day.month0() as usize].into() } else { day.format("%b").to_string() }
}

pub fn long_date(store: &Store, day: NaiveDate) -> String {
    if is_german(store) {
        format!("{}. {} {}", day.day(), MONTHS_DE[day.month0() as usize], day.year())
    } else {
        day.format(if store.locale.british() { "%-d %B %Y" } else { "%B %-d, %Y" }).to_string()
    }
}

pub fn long_weekday(store: &Store, day: NaiveDate) -> String {
    const DE: [&str; 7] = ["Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag", "Sonntag"];
    if is_german(store) { DE[day.weekday().num_days_from_monday() as usize].into() } else { day.format("%A").to_string() }
}

/// Such as "Saturday, December 27".
pub fn weekday_and_day(store: &Store, day: NaiveDate) -> String {
    let (weekday, month) = (long_weekday(store, day), month_name(store, day));
    match (is_german(store), store.locale.british()) {
        (true, _) => format!("{weekday}, {}. {month}", day.day()),
        (_, true) => format!("{weekday}, {} {month}", day.day()),
        _ => format!("{weekday}, {month} {}", day.day()),
    }
}

/// Two dates that name the month and year only once if they are the same.
pub fn date_range(store: &Store, first: NaiveDate, last: NaiveDate) -> String {
    let same_year = first.year() == last.year();
    let same_month = same_year && first.month() == last.month();
    if is_german(store) {
        let month = |day: NaiveDate| SHORT_MONTHS_DE[day.month0() as usize];
        let end = format!("{}. {} {}", last.day(), month(last), last.year());
        match (same_month, same_year) {
            (true, _) => format!("{}.–{end}", first.day()),
            (_, true) => format!("{}. {} – {end}", first.day(), month(first)),
            _ => format!("{}. {} {} – {end}", first.day(), month(first), first.year()),
        }
    } else if store.locale.british() {
        let last = last.format("%-d %b %Y");
        if same_month {
            return format!("{}–{last}", first.day());
        }
        format!("{} – {last}", first.format(if same_year { "%-d %b" } else { "%-d %b %Y" }))
    } else {
        let start = first.format(if same_year { "%b %-d" } else { "%b %-d, %Y" });
        format!("{start} – {}", last.format(if same_month { "%-d, %Y" } else { "%b %-d, %Y" }))
    }
}

/// The name of the month, also with the year.
pub fn month(store: &Store, at: &DateTime<Local>, year: bool) -> String {
    let name = if is_german(store) { MONTHS_DE[at.month0() as usize].to_string() } else { at.format("%B").to_string() };
    if year { format!("{name} {}", at.year()) } else { name }
}

pub fn with_unit(value: String, unit: &str, locale: &Locale) -> String {
    let space = match unit {
        "" | "°" => "",
        "%" if !["de", "fr", "cs", "fi", "sk", "sv", "bg", "ru"].iter().any(|l| locale.language.starts_with(l)) => "",
        _ => " ",
    };
    format!("{value}{space}{unit}")
}

fn date_time(store: &Store, state: &str) -> Option<String> {
    let at = DateTime::parse_from_rfc3339(state).ok()?.with_timezone(&Local);
    Some(long_date_time(store, at.naive_local()))
}

fn long_date_time(store: &Store, at: NaiveDateTime) -> String {
    let day = long_date(store, at.date());
    format!("{day} {} {}", if is_german(store) { "um" } else { "at" }, clock_time(store, at.time()))
}

/// A day, a time of day or both of them, which are the same in every time zone.
fn local_time(store: &Store, state: &str) -> Option<String> {
    if let Ok(day) = state.parse::<NaiveDate>() {
        return Some(long_date(store, day));
    }
    let clock = |text: &str| NaiveTime::parse_from_str(text, "%H:%M:%S%.f").or_else(|_| NaiveTime::parse_from_str(text, "%H:%M")).ok();
    match state.split_once(' ') {
        Some((day, time)) => Some(long_date_time(store, day.parse::<NaiveDate>().ok()?.and_time(clock(time)?))),
        None => Some(time_of_day(store, clock(state)?)),
    }
}

pub fn state(store: &Store, entity: &Entity) -> String {
    let (value, unit) = state_parts(store, entity);
    with_unit(value, &unit, &store.locale)
}

/// The state without its unit, and the unit.
pub fn state_parts(store: &Store, entity: &Entity) -> (String, String) {
    let plain = |text: String| (text, String::new());
    let state = entity.state.as_str();
    let domain = entity.domain();
    if state == "unavailable" {
        return plain(text(store, "unavailable").into());
    }
    if state == "unknown" {
        return plain(text(store, "unknown").into());
    }
    let class = entity.attr_str("device_class").unwrap_or("");
    let registry = store.registry.get(&entity.id);
    let translated = |suffix: &str| {
        let r = registry?;
        let key = r.translation_key.as_ref()?;
        store
            .translations
            .get(&format!("component.{}.entity.{domain}.{key}.{suffix}", r.platform))
    };
    let unit = entity.attr_str("unit_of_measurement");
    if unit.is_some()
        || entity.attr("state_class").is_some()
        || matches!(domain, "counter" | "input_number" | "number")
    {
        // Whole numbers that change in whole steps have no decimals.
        let whole = |n: Option<f64>| n.is_some_and(|n| n.fract() == 0.0);
        let whole = whole(entity.attr_f64("step")) && whole(state.parse().ok());
        let digits = registry.and_then(|r| r.precision).or(whole.then_some(0));
        let value = number(state, digits, &store.locale);
        let unit = translated("unit_of_measurement").map(String::as_str).or(unit);
        return (value, unit.unwrap_or("").to_string());
    }
    if (is_timestamp_domain(domain) || matches!(class, "timestamp" | "uptime"))
        && let Some(text) = date_time(store, state)
    {
        return plain(text);
    }
    if matches!(domain, "date" | "input_datetime" | "time")
        && let Some(text) = local_time(store, state)
    {
        return plain(text);
    }
    let named = translated(&format!("state.{state}"))
        .or_else(|| {
            store
                .translations
                .get(&format!("component.{domain}.entity_component.{class}.state.{state}"))
        })
        .or_else(|| {
            store
                .translations
                .get(&format!("component.{domain}.entity_component._.state.{state}"))
        })
        .cloned()
        .unwrap_or_else(|| state.to_string());
    plain(named)
}

pub fn attribute(store: &Store, entity: &Entity, key: &str) -> Option<String> {
    let (value, unit) = attribute_parts(store, entity, key)?;
    Some(with_unit(value, &unit, &store.locale))
}

/// The name of a value that an attribute can have.
pub fn attribute_value(store: &Store, entity: &Entity, key: &str, value: &str) -> String {
    let domain = entity.domain();
    if key == "device_class" {
        let path = format!("component.{domain}.entity_component.{value}.name");
        return store.translations.get(&path).cloned().unwrap_or_else(|| value.to_string());
    }
    // Integrations can have names for the modes of their own devices.
    let own = store.registry.get(&entity.id).and_then(|r| {
        let name = r.translation_key.as_deref()?;
        let path = format!("component.{}.entity.{domain}.{name}.state_attributes.{key}.state.{value}", r.platform);
        store.translations.get(&path)
    });
    let general = || store.translations.get(&format!("component.{domain}.entity_component._.state_attributes.{key}.state.{value}"));
    own.or_else(general).cloned().unwrap_or_else(|| value.to_string())
}

/// The icon for a value of an attribute, or a dot.
pub fn attribute_icon(store: &Store, entity: &Entity, key: &str, value: &str) -> String {
    let own = store.registry.get(&entity.id).and_then(|r| {
        let entry = &store.entity_icons[r.platform.as_str()][entity.domain()][r.translation_key.as_deref()?];
        from_translations(&entry["state_attributes"][key], value)
    });
    let general = || from_translations(&store.component_icons[entity.domain()]["_"]["state_attributes"][key], value);
    glyph(&own.or_else(general).unwrap_or_else(|| "mdi:circle-medium".into()))
}

/// The icon for the level of a battery.
pub fn battery_icon(level: Option<f64>) -> String {
    match level {
        None => "mdi:battery-unknown".into(),
        Some(level) if level <= 5.0 => "mdi:battery-alert-variant-outline".into(),
        Some(level) => match (level / 10.0).round() as i64 {
            10.. => "mdi:battery".into(),
            step => format!("mdi:battery-{}", step * 10),
        },
    }
}

/// The value of an attribute without its unit, and the unit.
pub fn attribute_parts(store: &Store, entity: &Entity, key: &str) -> Option<(String, String)> {
    let value = entity.attr(key)?;
    let Some(number_value) = value.as_f64() else {
        let text = value.as_str().map_or_else(|| value.to_string(), str::to_string);
        return Some((attribute_value(store, entity, key, &text), String::new()));
    };
    let own = |name: &str, fallback: &str| entity.attr_str(name).unwrap_or(fallback).to_string();
    let unit = match key {
        "brightness" | "percentage" | "current_position" | "current_humidity" | "humidity" | "battery_level"
        | "cloud_coverage" => "%".to_string(),
        "temperature" | "current_temperature" | "target_temp_low" | "target_temp_high" | "apparent_temperature"
        | "dew_point" => own("temperature_unit", &store.temperature_unit),
        "wind_speed" | "wind_gust_speed" => own("wind_speed_unit", ""),
        "pressure" => own("pressure_unit", ""),
        "visibility" => own("visibility_unit", ""),
        "precipitation" => own("precipitation_unit", ""),
        _ => String::new(),
    };
    let text = match key {
        "brightness" => rounded(number_value / 255.0 * 100.0, 0, 0, &store.locale),
        "percentage" | "current_position" | "battery_level" => rounded(number_value, 0, 0, &store.locale),
        _ => rounded(number_value, 0, 3, &store.locale),
    };
    Some((text, unit))
}

/// Second line of a tile: `state_content` or the default of the domain.
pub fn state_content(store: &Store, entity: &Entity, configured: &Value, now: f64) -> String {
    let default: &[&str] = match entity.domain() {
        "climate" => &["state", "current_temperature"],
        "cover" | "valve" => &["state", "current_position"],
        "humidifier" => &["state", "current_humidity"],
        "fan" => &["percentage"],
        "light" => &["brightness"],
        "timer" => &["remaining_time"],
        "update" => &["install_status"],
        _ => &["state"],
    };
    let parts: Vec<&str> = match configured {
        Value::String(one) => vec![one.as_str()],
        Value::Array(many) => many.iter().filter_map(Value::as_str).collect(),
        _ => default.to_vec(),
    };
    let texts: Vec<String> = parts
        .into_iter()
        .filter_map(|part| match part {
            "state" => Some(match parse_time(&entity.state) {
                Some(at) if is_timestamp(entity) => relative_time(store, at, now),
                _ => state(store, entity),
            }),
            "remaining_time" if entity.domain() == "timer" => Some(remaining_time(store, entity, now)),
            "install_status" if entity.domain() == "update" => Some(install_status(store, entity)),
            "name" => Some(name(entity, &Value::Null)),
            "last_changed" | "last-changed" => Some(relative_time(store, entity.last_changed, now)),
            "last_updated" | "last-updated" => Some(relative_time(store, entity.last_updated, now)),
            // Without a value only the state counts, such as "off" or "closed".
            "brightness" | "percentage" | "current_position" if entity.attr_f64(part) == Some(0.0) => None,
            other => attribute(store, entity, other),
        })
        .collect();
    if texts.is_empty() {
        state(store, entity)
    } else {
        texts.join(" · ")
    }
}

pub(crate) fn parse_time(text: &str) -> Option<f64> {
    DateTime::parse_from_rfc3339(text).ok().map(|t| t.timestamp_millis() as f64 / 1000.0)
}

/// Whether the state is a time that tiles show as "5 minutes ago".
fn is_timestamp(entity: &Entity) -> bool {
    crate::color::is_timestamp_domain(entity.domain()) || entity.domain() == "sensor" && entity.attr_str("device_class") == Some("timestamp")
}

/// `1:05:00`, `5:00` or `30`.
pub fn clock(seconds: f64) -> String {
    let seconds = seconds.max(0.0) as i64;
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    match (h, m) {
        (0, 0) => s.to_string(),
        (0, _) => format!("{m}:{s:02}"),
        _ => format!("{h}:{m:02}:{s:02}"),
    }
}

/// The state of a timer, or how long it still runs.
pub fn remaining_time(store: &Store, entity: &Entity, now: f64) -> String {
    let state = state(store, entity);
    let remaining = match entity.state.as_str() {
        "active" => entity.attr_str("finishes_at").and_then(parse_time).map(|end| (end - now).max(0.0)),
        _ => entity.attr_str("remaining").map(|text| text.split(':').fold(0.0, |sum, part| sum * 60.0 + part.parse().unwrap_or(0.0))),
    };
    match remaining {
        _ if entity.state == "idle" => state,
        Some(0.0) => state,
        left if entity.state == "paused" => format!("{} ({state})", clock(left.unwrap_or(0.0))),
        left => clock(left.unwrap_or(0.0)),
    }
}

/// Also shows how far an installation is.
fn install_status(store: &Store, entity: &Entity) -> String {
    let installing = match entity.attr("in_progress") {
        Some(Value::Bool(yes)) => *yes,
        other => other.is_some_and(Value::is_number),
    };
    if !installing {
        let latest = entity.attr_str("latest_version").filter(|_| entity.state == "off");
        return latest.filter(|v| entity.attr_str("skipped_version") == Some(v)).map_or_else(|| state(store, entity), str::to_string);
    }
    let shows_progress = entity.attr_f64("supported_features").unwrap_or(0.0) as u64 & 4 != 0;
    match entity.attr_f64("update_percentage") {
        _ if !shows_progress => text(store, "installing").to_string(),
        None => text(store, "preparing").to_string(),
        Some(percentage) => {
            let digits = entity.attr_f64("display_precision").unwrap_or(0.0) as usize;
            let progress = with_unit(rounded(percentage, digits, digits, &store.locale), "%", &store.locale);
            format!("{} ({progress})", text(store, "installing"))
        }
    }
}

/// Days since the start of the week.
pub fn weekday_index(store: &Store, day: NaiveDate) -> u64 {
    store.locale.days_into_week(day).into()
}

/// Asks before tasks are removed from a list.
pub fn remove_question(store: &Store, count: usize) -> String {
    let one = count == 1;
    if is_german(store) {
        let what = if one { "Eintrag wird" } else { "Einträge werden" };
        format!("Erledigte Einträge entfernen?\n\n{count} {what} dauerhaft von der To-do-Liste entfernt.")
    } else {
        let what = if one { "item" } else { "items" };
        format!("Remove completed items?\n\n{count} {what} will be permanently removed from the to-do list.")
    }
}

pub fn relative_time(store: &Store, at: f64, now: f64) -> String {
    let local = |seconds: f64| DateTime::from_timestamp(seconds as i64, 0).unwrap_or_default().with_timezone(&Local).date_naive();
    relative(store, (now - at).max(0.0), local(at), local(now))
}

/// A time in the way that `time_format` of a row asks for: "relative", "total", "date", "time" or "datetime".
pub fn moment(store: &Store, text: &str, wanted: &Value, now: f64) -> Option<String> {
    let at = DateTime::parse_from_rfc3339(text).ok()?.with_timezone(&Local);
    let seconds = at.timestamp_millis() as f64 / 1000.0;
    let style = wanted["style"].as_str();
    Some(match wanted.as_str().or(wanted["type"].as_str()).unwrap_or("relative") {
        "date" if style == Some("short") => numeric_date(store, at.date_naive()),
        "date" => long_date(store, at.date_naive()),
        "time" if style == Some("long") => time_with_seconds(store, &at),
        "time" => time(store, &at),
        "datetime" if style == Some("short") => format!("{}, {}", numeric_date(store, at.date_naive()), clock_time(store, at.time())),
        "datetime" => long_date_time(store, at.naive_local()),
        "total" => {
            let today = DateTime::from_timestamp(now as i64, 0)?.with_timezone(&Local).date_naive();
            let (from, to) = if seconds <= now { (at.date_naive(), today) } else { (today, at.date_naive()) };
            let (count, en, de, de_many) = distance(store, (now - seconds).abs(), from, to);
            match (is_german(store), count) {
                (true, 1) => format!("1 {de}"),
                // "5 Tage", but "vor 5 Tagen".
                (true, _) if matches!(en, "day" | "month" | "year") => format!("{count} {}", de_many.trim_end_matches('n')),
                (true, _) => format!("{count} {de_many}"),
                (false, _) => format!("{count} {en}{}", if count == 1 { "" } else { "s" }),
            }
        }
        _ => due_time(store, seconds, now),
    })
}

/// The same for a time that can also be in the future, such as "In 3 days".
pub fn due_time(store: &Store, at: f64, now: f64) -> String {
    if at <= now {
        return relative_time(store, at, now);
    }
    // The distance has the same limits in both directions; only the words differ.
    let text = relative_time(store, now, at);
    match text.as_str() {
        "Jetzt" | "Now" => text,
        "Gestern" => "Morgen".into(),
        "Vorgestern" => "Übermorgen".into(),
        "Yesterday" => "Tomorrow".into(),
        _ => match (text.strip_prefix("Letzte"), text.strip_prefix("Last"), text.strip_prefix("Vor "), text.strip_suffix(" ago")) {
            (Some(rest), ..) => format!("Nächste{rest}"),
            (_, Some(rest), ..) => format!("Next{rest}"),
            (_, _, Some(rest), _) | (.., Some(rest)) => format!("In {rest}"),
            _ => text,
        },
    }
}

/// The same with abbreviations, for the middle of a text.
pub fn short_relative_time(store: &Store, at: f64, now: f64) -> String {
    const SHORT: [(&str, &str); 14] = [
        ("Sekunden", "Sek."), ("Sekunde", "Sek."), ("Minuten", "Min."), ("Minute", "Min."), ("Stunden", "Std."), ("Stunde", "Std."),
        ("seconds", "sec."), ("second", "sec."), ("minutes", "min."), ("minute", "min."), ("hours", "hr."), ("hour", "hr."),
        ("weeks", "wk."), ("months", "mo."),
    ];
    const LAST: [(&str, &str); 4] = [("week", "wk."), ("month", "mo."), ("years", "yr."), ("year", "yr.")];
    let long = relative_time(store, at, now);
    let words = long.split(' ').enumerate().map(|(index, word)| match SHORT.iter().chain(&LAST).find(|(from, _)| *from == word) {
        Some((_, short)) => short.to_string(),
        None if index == 0 => word.to_lowercase(),
        None => word.to_string(),
    });
    words.collect::<Vec<_>>().join(" ")
}

/// Same limits and rounding as the original: "4.6 minutes" are 5, and days,
/// weeks and months follow the calendar.
fn distance(store: &Store, seconds: f64, from: NaiveDate, to: NaiveDate) -> (i64, &'static str, &'static str, &'static str) {
    let (minutes, hours) = (seconds / 60.0, seconds / 3600.0);
    let days = (to - from).num_days();
    let week = |date: NaiveDate| {
        date - chrono::Duration::days(weekday_index(store, date) as i64)
    };
    let weeks = (week(to) - week(from)).num_weeks();
    let years = i64::from(to.year() - from.year());
    let months = years * 12 + i64::from(to.month()) - i64::from(from.month());
    if seconds < 59.0 {
        (seconds.round() as i64, "second", "Sekunde", "Sekunden")
    } else if minutes < 59.0 {
        (minutes.round() as i64, "minute", "Minute", "Minuten")
    } else if hours < 22.0 || days == 0 {
        (hours.round() as i64, "hour", "Stunde", "Stunden")
    } else if days < 5 || weeks == 0 {
        (days, "day", "Tag", "Tagen")
    } else if weeks < 4 || months == 0 {
        (weeks, "week", "Woche", "Wochen")
    } else if months < 11 || years == 0 {
        (months, "month", "Monat", "Monaten")
    } else {
        (years, "year", "Jahr", "Jahren")
    }
}

fn relative(store: &Store, seconds: f64, from: NaiveDate, to: NaiveDate) -> String {
    let (count, en, de, de_many) = distance(store, seconds, from, to);
    if is_german(store) {
        match (count, en) {
            (0, "second") => "Jetzt".into(),
            (1, "day") => "Gestern".into(),
            (2, "day") => "Vorgestern".into(),
            (1, "week") => "Letzte Woche".into(),
            (1, "month") => "Letzten Monat".into(),
            (1, "year") => "Letztes Jahr".into(),
            _ => format!("Vor {count} {}", if count == 1 { de } else { de_many }),
        }
    } else {
        match (count, en) {
            (0, "second") => "Now".into(),
            (1, "day") => "Yesterday".into(),
            (1, "week" | "month" | "year") => format!("Last {en}"),
            _ => format!("{count} {en}{} ago", if count == 1 { "" } else { "s" }),
        }
    }
}

fn from_translations(entry: &Value, state: &str) -> Option<String> {
    if let Some(icon) = entry["state"][state].as_str() {
        return Some(icon.to_string());
    }
    if let (Some(range), Ok(value)) = (entry["range"].as_object(), state.parse::<f64>()) {
        let best = range
            .iter()
            .filter_map(|(from, icon)| Some((from.parse::<f64>().ok()?, icon.as_str()?)))
            .filter(|(from, _)| *from <= value)
            .max_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, icon)) = best {
            return Some(icon.to_string());
        }
    }
    entry["default"].as_str().map(str::to_string)
}

/// Same order as the frontend: card, registry, attribute, platform, special
/// cases, device class, domain.
pub fn icon(store: &Store, entity: &Entity, configured: &Value) -> String {
    let domain = entity.domain();
    let registry = store.registry.get(&entity.id);
    if let Some(icon) = configured
        .as_str()
        .or_else(|| registry.and_then(|r| r.icon.as_deref()))
        .or_else(|| entity.attr_str("icon"))
    {
        return glyph(icon);
    }
    let platform = registry.and_then(|r| {
        let entry = &store.entity_icons[r.platform.as_str()][domain][r.translation_key.as_deref()?];
        from_translations(entry, &entity.state)
    });
    let special = || match domain {
        "sun" if entity.state == "above_horizon" => Some("mdi:white-balance-sunny".to_string()),
        "sun" => Some("mdi:weather-night".to_string()),
        "input_datetime" if entity.attr("has_date") != Some(&Value::Bool(true)) => {
            Some("mdi:clock".to_string())
        }
        "input_datetime" if entity.attr("has_time") != Some(&Value::Bool(true)) => {
            Some("mdi:calendar".to_string())
        }
        _ => None,
    };
    let component = || {
        let icons = &store.component_icons[domain];
        let entry = entity
            .attr_str("device_class")
            .and_then(|class| icons.get(class))
            .unwrap_or(&icons["_"]);
        // A battery icon has steps that the server does not send.
        if domain == "sensor"
            && entity.attr_str("device_class") == Some("battery")
            && let Ok(level) = entity.state.parse::<f64>()
        {
            return Some(battery_icon(Some(level)));
        }
        from_translations(entry, &entity.state)
    };
    // Domains for which the server has no icons.
    let fallback = || match domain {
        "counter" => "mdi:counter",
        "input_boolean" => "mdi:toggle-switch",
        "input_button" => "mdi:button-pointer",
        "input_datetime" => "mdi:calendar-clock",
        "input_number" | "number" => "mdi:ray-vertex",
        "input_select" | "select" => "mdi:format-list-bulleted",
        "input_text" | "text" => "mdi:form-textbox",
        "schedule" => "mdi:calendar-clock",
        "timer" => "mdi:timer-outline",
        "group" => "mdi:google-circles-communities",
        "plant" => "mdi:flower",
        "proximity" => "mdi:apple-safari",
        _ => "mdi:bookmark",
    };
    glyph(&platform.or_else(special).or_else(component).unwrap_or_else(|| fallback().into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounds_halves_like_a_browser() {
        let locale = Store::new("en").locale;
        let cases = [("64.5", 0), ("65.5", 0), ("-64.5", 0), ("0.125", 2), ("0.375", 2), ("1.005", 2), ("2.5", 0), ("0.5", 0), ("-0.5", 0), ("1.45", 1), ("0.25", 1)];
        let all = cases.map(|(value, digits)| number(value, Some(digits), &locale));
        assert_eq!(all, ["65", "66", "-65", "0.13", "0.38", "1.01", "3", "1", "-1", "1.5", "0.3"]);
        // Nothing is added to what is not rounded.
        assert_eq!(["64.49", "0.0", "0.1", "0.4"].map(|v| number(v, Some(0), &locale)), ["64", "0", "0", "0"]);
        assert_eq!(number("0.1", Some(20), &locale).len(), 22);
        assert_eq!(number("21.55", None, &locale), "21.55");
    }

    #[test]
    fn tiles_describe_special_entities() {
        let mut store = Store::new("en");
        store.apply_states(&serde_json::json!({"a": {
            "timer.a": {"s": "active", "a": {"remaining": "0:05:00", "finishes_at": "1970-01-01T00:20:00+00:00"}},
            "timer.p": {"s": "paused", "a": {"remaining": "1:02:03"}},
            "cover.c": {"s": "closed", "a": {"current_position": 0}},
            "scene.s": {"s": "1970-01-01T00:10:00+00:00", "a": {}},
            "update.u": {"s": "on", "a": {"in_progress": true, "update_percentage": 40, "supported_features": 5}},
        }}));
        let content = |id: &str| state_content(&store, store.get(id).unwrap(), &Value::Null, 900.0);
        assert_eq!(content("timer.a"), "5:00");
        assert_eq!(content("timer.p"), "1:02:03 (Paused)");
        assert_eq!(content("cover.c"), "Closed");
        assert_eq!(content("scene.s"), "5 minutes ago");
        assert_eq!(content("update.u"), "Installing (40%)");
    }

    #[test]
    fn relative_times_follow_the_original() {
        let (de, en) = (Store::new("de"), Store::new("en"));
        let day = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
        // A Wednesday.
        let today = day(2026, 12, 23);
        for (seconds, from, german, english) in [
            (0.3, today, "Jetzt", "Now"),
            (9.0, today, "Vor 9 Sekunden", "9 seconds ago"),
            (59.0, today, "Vor 1 Minute", "1 minute ago"),
            (276.0, today, "Vor 5 Minuten", "5 minutes ago"),
            (3560.0, today, "Vor 1 Stunde", "1 hour ago"),
            (79000.0, day(2026, 12, 22), "Vor 22 Stunden", "22 hours ago"),
            (90000.0, day(2026, 12, 22), "Gestern", "Yesterday"),
            (180000.0, day(2026, 12, 21), "Vorgestern", "2 days ago"),
            (6.0 * 86400.0, day(2026, 12, 17), "Letzte Woche", "Last week"),
            (21.0 * 86400.0, day(2026, 12, 2), "Vor 3 Wochen", "3 weeks ago"),
            (40.0 * 86400.0, day(2026, 11, 13), "Letzten Monat", "Last month"),
            (400.0 * 86400.0, day(2025, 11, 18), "Letztes Jahr", "Last year"),
        ] {
            assert_eq!(relative(&de, seconds, from, today), german);
            assert_eq!(relative(&en, seconds, from, today), english);
        }
        assert_eq!(relative_time(&de, 1000.0, 1009.0), "Vor 9 Sekunden");
    }
    use serde_json::json;

    fn entity(id: &str, state: &str, attributes: Value) -> Entity {
        Entity {
            id: id.into(),
            state: state.into(),
            attributes: attributes.as_object().unwrap().clone(),
            ..Default::default()
        }
    }

    #[test]
    fn numbers_follow_the_language() {
        assert_eq!(number("1234.5", None, &Locale::new("en")), "1,234.5");
        assert_eq!(number("1234.5", Some(2), &Locale::new("de")), "1.234,50");
        assert_eq!(number("-0.04", Some(1), &Locale::new("en")), "0.0");
        assert_eq!(number("abc", None, &Locale::new("en")), "abc");
    }

    #[test]
    fn a_profile_can_change_the_formats() {
        let at = NaiveDate::from_ymd_opt(2026, 12, 4).unwrap().and_hms_opt(8, 5, 9).unwrap().and_local_timezone(Local).unwrap();
        let look = |language: &str, profile: Value| {
            let mut store = Store::new(language);
            store.locale = store.locale.with_profile(&profile);
            [time(&store, &at), exact_time(&store, &at), long_date_time(&store, at.naive_local()), hour(&store, at.time()), numeric_date(&store, at.date_naive())]
        };
        let (twelve, day) = (json!({"time_format": "12", "date_format": "YMD"}), json!({"time_format": "24", "date_format": "DMY"}));
        assert_eq!(look("de", Value::Null), ["8:05", "08:05:09", "4. Dezember 2026 um 08:05", "08 Uhr", "4.12.2026"]);
        assert_eq!(look("de", twelve.clone()), ["8:05 AM", "8:05:09 AM", "4. Dezember 2026 um 8:05 AM", "8 AM", "2026.12.4"]);
        assert_eq!(look("en", Value::Null), ["8:05 AM", "8:05:09 AM", "December 4, 2026 at 8:05 AM", "8 AM", "12/4/2026"]);
        assert_eq!(look("en", day), ["08:05", "08:05:09", "December 4, 2026 at 08:05", "08", "4/12/2026"]);
        assert_eq!(look("en-GB", Value::Null), ["8:05", "08:05:09", "4 December 2026 at 08:05", "08", "04/12/2026"]);
        assert_eq!(look("en-GB", twelve), ["8:05 am", "8:05:09 am", "4 December 2026 at 8:05 am", "8 am", "2026/12/04"]);
    }

    #[test]
    fn dates_and_times_are_written_out() {
        let show = |language: &str, id: &str, value: &str| state(&Store::new(language), &entity(id, value, json!({})));
        assert_eq!(show("de", "date.a", "2020-01-01"), "1. Januar 2020");
        assert_eq!(show("en", "input_datetime.a", "2026-12-24 08:05:00"), "December 24, 2026 at 8:05 AM");
        assert_eq!(show("de", "input_datetime.a", "2026-12-24 08:05:00"), "24. Dezember 2026 um 08:05");
        assert_eq!(show("en", "time.a", "20:05:00"), "8:05 PM");
        assert_eq!(show("en", "time.a", "soon"), "soon");
        assert_eq!(show("en", "sensor.a", "2020-01-01"), "2020-01-01");
    }

    #[test]
    fn states_are_translated_and_have_units() {
        let store = Store::new("en");
        assert_eq!(state(&store, &entity("switch.a", "on", json!({}))), "On");
        let wet = entity("binary_sensor.a", "on", json!({"device_class": "moisture"}));
        assert_eq!(state(&store, &wet), "Wet");
        let temperature = json!({"unit_of_measurement": "°C"});
        assert_eq!(state(&store, &entity("sensor.t", "15.6", temperature)), "15.6 °C");
        assert_eq!(state(&store, &entity("sensor.h", "54", json!({"unit_of_measurement": "%"}))), "54%");
    }

    #[test]
    fn tiles_show_the_default_content_of_the_domain() {
        let store = Store::new("en");
        let light = entity("light.a", "on", json!({"brightness": 180}));
        assert_eq!(state_content(&store, &light, &Value::Null, 0.0), "71%");
        let off = entity("light.a", "off", json!({"brightness": null}));
        assert_eq!(state_content(&store, &off, &Value::Null, 0.0), "Off");
        let cover = entity("cover.a", "open", json!({"current_position": 70}));
        assert_eq!(state_content(&store, &cover, &Value::Null, 0.0), "Open · 70%");
    }

    #[test]
    fn finds_every_icon() {
        for line in GLYPHS.lines() {
            let (name, code) = line.split_once(' ').unwrap();
            assert_eq!(code_point(name), char::from_u32(u32::from_str_radix(code, 16).unwrap()), "{name}");
        }
        for missing in ["", "zzz", "aaa", "home-", "hom", "0"] {
            assert_eq!(code_point(missing), None, "{missing}");
        }
    }

    #[test]
    fn icons_come_from_home_assistant() {
        let store = Store::new("en");
        let off = entity("light.a", "off", json!({}));
        assert_eq!(icon(&store, &off, &Value::Null), glyph("mdi:lightbulb-off"));
        assert_eq!(icon(&store, &off, &json!("mdi:sofa")), glyph("mdi:sofa"));
        assert_ne!(glyph("mdi:sofa"), glyph("mdi:does-not-exist"));
    }

    #[test]
    fn abbreviates_relative_times() {
        let (de, en) = (Store::new("de"), Store::new("en"));
        let now = 1_767_614_400.0;
        for (seconds, german, english) in [
            (0.0, "jetzt", "now"), (1.0, "vor 1 Sek.", "1 sec. ago"), (300.0, "vor 5 Min.", "5 min. ago"), (7200.0, "vor 2 Std.", "2 hr. ago"),
            (86400.0, "gestern", "yesterday"), (18.0 * 86400.0, "vor 3 Wochen", "3 wk. ago"), (800.0 * 86400.0, "vor 3 Jahren", "3 yr. ago"),
        ] {
            assert_eq!(short_relative_time(&de, now - seconds, now), german);
            assert_eq!(short_relative_time(&en, now - seconds, now), english);
        }
    }

    #[test]
    fn due_times_can_be_in_the_future() {
        use chrono::TimeZone;
        let at = |day: u32, month: u32, hour: u32| {
            Local.with_ymd_and_hms(2026, month, day, hour, 0, 0).unwrap().timestamp() as f64
        };
        // A Wednesday.
        let now = at(9, 9, 12);
        let times = [at(9, 9, 15), at(10, 9, 23), at(11, 9, 23), at(12, 9, 23), at(16, 9, 12), at(5, 10, 12), at(20, 11, 12), at(7, 9, 12)];
        let texts = |language: &str| times.map(|t| due_time(&Store::new(language), t, now));
        assert_eq!(
            texts("de"),
            ["In 3 Stunden", "Morgen", "Übermorgen", "In 3 Tagen", "Nächste Woche", "Nächsten Monat", "In 2 Monaten", "Vorgestern"]
        );
        assert_eq!(
            texts("en"),
            ["In 3 hours", "Tomorrow", "In 2 days", "In 3 days", "Next week", "Next month", "In 2 months", "2 days ago"]
        );
    }

    #[test]
    fn whole_steps_have_no_decimals() {
        let show = |value: &str, step: f64| {
            let mut store = Store::new("en");
            store.apply_states(&json!({"a": {"number.a": {"s": value, "a": {"step": step}}}}));
            state(&store, store.get("number.a").unwrap())
        };
        assert_eq!([show("42.0", 1.0), show("42.5", 1.0), show("42.0", 0.5)], ["42", "42.5", "42.0"]);
    }
}
