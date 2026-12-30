//! The cards that show how energy, power, water and gas flow through the house.
//!
//! Sizes and behaviour follow the Home Assistant frontend (Apache-2.0), see
//! NOTICE.md.

use crate::canvas::{Align, Canvas, rgb, wrap};
use crate::card::{Card, GridSize};
use crate::cards::{Builder, flag};
use crate::chart_touch::{self, Line, Place, Tip, quiet};
use crate::color::{PRIMARY, Rgb};
use crate::energy::{self, Device, Energy, Flows, Kind, Meters, Source};
use crate::energy_cards::{BATTERY_IN, BATTERY_OUT, GAS, GRID_IN, SOLAR, WATER, grid_out, shade};
use crate::energy_graph::named;
use crate::features::Press;
use crate::format;
use crate::grid::Rect;
use crate::history::COLORS;
use crate::sankey::{Link, Node, Sankey, Spot, fill};
use serde_json::Value;
use slint::Color;
use std::collections::{BTreeMap, BTreeSet, HashMap};

const PADDING: f32 = 17.0;
/// Below the title.
const GAP: f32 = 16.0;
/// Devices with a smaller part of everything are shown as one.
const SMALL: f64 = 0.001;
/// Devices behind one node, unless the card says something else.
const MOST: usize = 20;
/// Screens that count as small, with the bar for the views.
const NARROW: f32 = 450.0;
const LOW: f32 = 500.0;
const HEADER: f32 = 56.0;
const HOME: &str = "home";
const GALLON: f64 = 3.785_411_784;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Flow {
    /// Energy in the selected period.
    Energy,
    /// Power right now.
    Power,
    /// Water or gas in the selected period.
    Total(Kind),
    /// Water or gas right now.
    Now(Kind),
}

#[derive(Default)]
struct Graph {
    nodes: Vec<Node>,
    links: Vec<Link>,
}

/// How the devices are shown.
struct Plan<'a> {
    devices: Vec<Device>,
    /// Whether they are named by the sensors for what flows right now.
    live: bool,
    root: &'a str,
    /// What goes through the root.
    total: f64,
    /// Smaller differences are not shown as something that was not measured.
    floor: f64,
    /// Whether small devices together are a whole number.
    whole: bool,
}

impl Plan<'_> {
    fn id<'d>(&self, device: &'d Device) -> Option<&'d String> {
        if self.live { device.rate.as_ref() } else { Some(&device.id) }
    }
}

/// Sources of one kind and direction, with their part of what flows at a time.
struct Side {
    id: String,
    values: Option<BTreeMap<i64, f64>>,
    /// What a battery has measured itself, by the other side.
    ways: Option<Vec<(&'static str, BTreeMap<i64, f64>)>>,
}

type Parts = Vec<(String, f64)>;

/// Splits a flow by the parts on both sides, and adds that to the links.
fn split(links: &mut Vec<Link>, value: f64, sources: &[(String, f64)], targets: &[(String, f64)]) {
    let all = |parts: &[(String, f64)]| parts.iter().map(|p| p.1.max(0.0)).sum::<f64>();
    let whole = all(sources) * all(targets);
    if value.is_nan() || value <= 0.0 || whole <= 0.0 {
        return;
    }
    for (source, a) in sources.iter().filter(|s| s.1 > 0.0) {
        for (target, b) in targets.iter().filter(|t| t.1 > 0.0) {
            let part = value * a * b / whole;
            match links.iter_mut().find(|l| l.source == *source && l.target == *target) {
                Some(link) => link.value = Some(link.value.unwrap_or(0.0) + part),
                None => links.push(Link::new(source, target, Some(part))),
            }
        }
    }
}

/// Lets devices belong to the next one above them that has a value.
fn adopt(devices: &[Device], has_value: impl Fn(&Device) -> bool) -> Vec<Device> {
    let usable: BTreeSet<&String> = devices.iter().filter(|d| has_value(d)).map(|d| &d.id).collect();
    let above = |id: &String| devices.iter().find(|d| d.id == *id).and_then(|d| d.parent.as_ref());
    let parent = |device: &Device| {
        let mut parent = device.parent.as_ref();
        for _ in 0..devices.len() {
            match parent {
                Some(id) if !usable.contains(id) => parent = above(id),
                _ => break,
            }
        }
        parent.filter(|id| usable.contains(id)).cloned()
    };
    devices.iter().map(|d| Device { parent: parent(d), ..d.clone() }).collect()
}

/// The devices as numbers, with what is above them.
struct Tree<'a> {
    devices: &'a [Device],
    values: Vec<Option<f64>>,
    /// Whether a device is a node of its own.
    shown: Vec<bool>,
}

impl Tree<'_> {
    fn find(&self, id: &str) -> Option<usize> {
        self.devices.iter().position(|d| d.id == id)
    }

    /// The devices above one, from the nearest on.
    fn above(&self, index: usize) -> Vec<usize> {
        let mut found = vec![];
        let mut next = self.devices[index].parent.as_deref();
        while let Some(at) = next.and_then(|id| self.find(id)).filter(|at| !found.contains(at)) {
            found.push(at);
            next = self.devices[at].parent.as_deref();
        }
        found
    }

    fn parent(&self, index: usize) -> Option<usize> {
        self.above(index).into_iter().find(|a| *a != index && self.shown[*a])
    }

    /// Hides the smallest devices where there are more than `most`, with all below them.
    fn limit(&mut self, most: usize) {
        let mut children: BTreeMap<Option<usize>, Vec<usize>> = BTreeMap::new();
        for index in (0..self.devices.len()).filter(|i| self.shown[*i]) {
            children.entry(self.parent(index)).or_default().push(index);
        }
        let mut hidden: BTreeSet<usize> = BTreeSet::new();
        let mut queue = vec![None];
        let mut seen = BTreeSet::new();
        while let Some(parent) = queue.pop() {
            let Some(own) = children.get(&parent) else { continue };
            if own.len() > most {
                let mut ranked = own.clone();
                ranked.sort_by(|a, b| self.values[*a].unwrap_or(0.0).total_cmp(&self.values[*b].unwrap_or(0.0)));
                // A single one would be shown with its name.
                let mut gone: Vec<usize> = ranked.into_iter().take((own.len() - most).max(2)).collect();
                while let Some(one) = gone.pop() {
                    if hidden.insert(one) {
                        gone.extend(children.get(&Some(one)).into_iter().flatten());
                    }
                }
            }
            queue.extend(own.iter().filter(|c| !hidden.contains(*c) && seen.insert(**c)).map(|c| Some(*c)));
        }
        for index in hidden {
            self.shown[index] = false;
        }
    }
}

impl Graph {
    fn node(&mut self, id: impl Into<String>, label: impl Into<String>, value: f64, color: Color, index: usize) -> &mut Node {
        self.nodes.push(Node { id: id.into(), label: label.into(), value, color, index, entity: None, group: None });
        let last = self.nodes.len() - 1;
        &mut self.nodes[last]
    }

    fn link(&mut self, source: &str, target: &str, value: impl Into<Option<f64>>) {
        self.links.push(Link::new(source, target, value.into()));
    }
}

/// Puts devices behind those they belong to. Each step is one column.
fn columns(parents: &HashMap<String, String>, nodes: &[Node]) -> Vec<usize> {
    let depth = |id: &String| {
        let (mut depth, mut at) = (0, id);
        while let Some(parent) = parents.get(at).filter(|_| depth < nodes.len()) {
            (depth, at) = (depth + 1, parent);
        }
        depth
    };
    let is_parent = |id: &String| parents.values().any(|p| p == id);
    let last = nodes.iter().map(|n| depth(&n.id)).max().unwrap_or(0);
    // Without anything behind it, a device is in the last column.
    nodes.iter().map(|n| if is_parent(&n.id) { depth(&n.id) } else { last }).collect()
}

impl Builder<'_> {
    fn unknown(&self) -> Color {
        rgb(self.disabled)
    }

    fn entity_of(&self, id: &str) -> Option<String> {
        self.context.store.get(id).map(|e| e.id.clone())
    }

    /// The devices, grouped by floors and areas, and what they have not measured.
    fn sankey_devices(&self, graph: &mut Graph, card: &Value, energy: &Energy, plan: &Plan, value: &dyn Fn(&str) -> f64) {
        let store = self.context.store;
        let text = |key| format::text(store, key);
        let devices = &plan.devices;
        let values: Vec<Option<f64>> = devices.iter().map(|d| plan.id(d).map(|id| value(id))).collect();
        let least = plan.total * SMALL;
        let shown = values.iter().map(|v| v.is_some_and(|v| v >= least)).collect();
        let mut tree = Tree { devices, values, shown };
        let most = card["max_devices"].as_f64().map_or(MOST, |m| if m > 0.0 { m as usize } else { usize::MAX });
        tree.limit(most.max(1));

        let mut nodes = Graph::default();
        // Nodes with the ones they belong to, in this order.
        let mut parents: Vec<(String, String)> = vec![];
        let mut rest = plan.total;
        // Links a node to the one it belongs to, or else it is a part of the whole.
        let mut attach = |nodes: &mut Graph, id: String, value: f64, parent: Option<String>| match parent {
            Some(parent) => {
                nodes.link(&parent, &id, None);
                parents.push((id, parent));
            }
            None => rest -= value,
        };
        let name = |index: usize| plan.id(&devices[index]).cloned().unwrap_or_default();
        let add = |nodes: &mut Graph, index: usize| {
            let (id, value) = (name(index), tree.values[index].unwrap_or(0.0));
            let label = energy.label_among(store, devices, &devices[index], |d| plan.id(d));
            nodes.node(id.clone(), label, value, rgb(COLORS[index % COLORS.len()]), 0).entity = self.entity_of(&id);
            (id, value)
        };
        let mut small: Vec<(Option<usize>, Vec<usize>)> = vec![];
        for index in (0..devices.len()).filter(|i| tree.values[*i].is_some()) {
            let parent = tree.parent(index);
            if tree.shown[index] {
                let (id, value) = add(&mut nodes, index);
                attach(&mut nodes, id, value, parent.map(name));
                continue;
            }
            match small.iter_mut().find(|s| s.0 == parent) {
                Some(group) => group.1.push(index),
                None => small.push((parent, vec![index])),
            }
        }
        for (parent, mut group) in small {
            // What is below another small one is already counted there.
            group.retain(|index| {
                let nearest = tree.above(*index).into_iter().find(|a| tree.values[*a].is_some());
                nearest.is_none_or(|a| tree.shown[a])
            });
            let sum: f64 = group.iter().filter_map(|i| tree.values[*i]).sum();
            if sum <= 0.0 {
                continue;
            }
            if let [index] = group[..] {
                let (id, value) = add(&mut nodes, index);
                attach(&mut nodes, id, value, parent.map(name));
                continue;
            }
            let parent = parent.map(name);
            let id = format!("other_{}", parent.as_deref().unwrap_or(plan.root));
            nodes.node(id.clone(), text("energy.other"), if plan.whole { sum.ceil() } else { sum }, self.unknown(), 0);
            attach(&mut nodes, id, sum, parent);
        }
        let mut done: BTreeSet<String> = BTreeSet::new();
        for (_, parent) in parents.clone() {
            let Some(own) = nodes.nodes.iter().find(|n| n.id == parent).map(|n| n.value) else { continue };
            if !done.insert(parent.clone()) {
                continue;
            }
            let below: f64 = nodes.nodes.iter().filter(|n| parents.iter().any(|p| p.0 == n.id && p.1 == parent)).map(|n| n.value).sum();
            let missing = own - below;
            if missing > plan.floor {
                let id = format!("untracked_{parent}");
                nodes.node(id.clone(), text("energy.untracked_use"), missing, self.unknown(), 0);
                nodes.link(&parent, &id, missing);
                parents.push((id, parent));
            }
        }
        graph.links.append(&mut nodes.links);

        let parents: HashMap<String, String> = parents.into_iter().collect();
        self.sankey_rooms(graph, card, energy, plan.root, &nodes.nodes, &parents);
        let columns = columns(&parents, &nodes.nodes);
        let last = columns.iter().copied().max().unwrap_or(0);
        graph.nodes.extend(nodes.nodes.into_iter().zip(columns).map(|(node, column)| Node { index: 4 + column, ..node }));
        if rest > plan.floor {
            graph.node("untracked", text("energy.untracked_use"), rest, self.unknown(), 4 + last);
            graph.link(plan.root, "untracked", rest);
        }
    }

    /// Links the devices to their areas, and these to their floors.
    fn sankey_rooms(&self, graph: &mut Graph, card: &Value, energy: &Energy, root: &str, nodes: &[Node], parents: &HashMap<String, String>) {
        /// Name, sum and devices of an area.
        type Area<'n> = (Option<String>, f64, Vec<&'n Node>);
        let (by_floor, by_area) = (flag(&card["group_by_floor"], true), flag(&card["group_by_area"], true));
        let top = nodes.iter().filter(|n| !parents.contains_key(&n.id));
        if !by_floor && !by_area {
            top.for_each(|n| graph.link(root, &n.id, n.value));
            return;
        }
        let mut areas: Vec<Area> = vec![(None, 0.0, vec![])];
        // Floors with the numbers of their areas. The first one is for those without a floor.
        let mut floors: Vec<(Option<(String, Option<i64>)>, Vec<usize>)> = vec![(None, vec![0])];
        for node in top {
            let area = node.entity.as_ref().and_then(|id| energy.rooms.get(id));
            let index = areas.iter().position(|a| a.0.as_ref() == area).unwrap_or_else(|| {
                areas.push((area.cloned(), 0.0, vec![]));
                let floor = area.and_then(|a| energy.floors.get(a));
                match floors.iter_mut().find(|f| f.0.as_ref() == floor) {
                    Some(known) if floor.is_none() => known.1.insert(0, areas.len() - 1),
                    Some(known) => known.1.push(areas.len() - 1),
                    None => floors.push((floor.cloned(), vec![areas.len() - 1])),
                }
                areas.len() - 1
            });
            areas[index].1 += node.value;
            areas[index].2.push(node);
        }
        // The highest floor comes first.
        floors.sort_by_key(|f| std::cmp::Reverse(f.0.as_ref().and_then(|f| f.1)));
        for (floor, own) in floors {
            let floor_id = match floor.filter(|_| by_floor) {
                None => root.to_string(),
                Some((name, _)) => {
                    let id = format!("floor_{name}");
                    graph.node(id.clone(), name, own.iter().map(|a| areas[*a].1).sum(), rgb(PRIMARY), 2);
                    graph.link(root, &id, None);
                    id
                }
            };
            for index in own {
                let (name, sum, devices) = &areas[index];
                let mut from = floor_id.clone();
                if let Some(name) = name.as_ref().filter(|_| by_area) {
                    from = format!("area_{name}");
                    graph.node(from.clone(), name, *sum, rgb(PRIMARY), 3);
                    graph.link(&floor_id, &from, *sum);
                }
                devices.iter().for_each(|d| graph.link(&from, &d.id, d.value));
            }
        }
    }

    fn home_label(&self, energy: &Energy) -> String {
        energy.of(Kind::Home).find_map(|s| s.name.clone()).unwrap_or_else(|| self.context.store.home_name.clone())
    }

    /// Whether sources of one kind are one node.
    fn joins(&self, card: &Value, default: bool) -> bool {
        let selected = energy::key(card).ok().and_then(|key| self.context.store.selections.get(key)?.combine);
        flag(&card["combine_sources"], selected.unwrap_or(default))
    }

    /// The name of a source that is shown apart from others, and of the side it stands for.
    fn side_label(&self, energy: &Energy, source: &Source, id: &str, outward: bool) -> String {
        let store = self.context.store;
        let both = !source.from.is_empty() && !source.to.is_empty();
        let main = || source.from.first().or(source.to.first()).map(|id| energy.label(store, id));
        let name = source.name.clone().or_else(|| source.ways.as_ref().and_then(|_| main()));
        let key = match (source.kind, outward) {
            (Kind::Battery, false) => "energy.discharged",
            (Kind::Battery, true) => "energy.charged",
            (Kind::Grid, false) if both => "energy.imported",
            (Kind::Grid, true) if both => "energy.exported",
            _ => return name.unwrap_or_else(|| energy.label(store, id)),
        };
        name.map_or_else(|| energy.label(store, id), |name| named(format::text(store, key), &name))
    }

    /// Nodes and links for batteries, grid and solar panels, each kind as one.
    fn sankey_sources(&self, total: &Meters, flows: &Flows, measured: bool) -> Graph {
        let text = |key| format::text(self.context.store, key);
        let mut graph = Graph::default();
        // In the statistics a meter without a value still has its links.
        let there = |value: Option<f64>| value.filter(|v| measured || *v > 0.0);
        let some = |graph: &mut Graph, source: &str, target: &str, value: f64| {
            if value > 0.0 {
                graph.link(source, target, value);
            }
        };
        if let Some(value) = there(total.from_battery) {
            graph.node("battery", text("energy.battery"), value, rgb(BATTERY_OUT), 0);
            graph.link("battery", HOME, flows.used_battery);
        }
        if let Some(value) = there(total.to_battery) {
            graph.node("battery_in", text("energy.battery"), value, rgb(BATTERY_IN), 1);
            some(&mut graph, "grid", "battery_in", flows.grid_to_battery);
            some(&mut graph, "solar", "battery_in", flows.solar_to_battery);
        }
        if let Some(value) = there(total.from_grid) {
            graph.node("grid", text("energy.grid"), value, rgb(GRID_IN), 0);
            graph.link("grid", HOME, flows.used_grid);
        }
        if let Some(value) = there(total.solar) {
            graph.node("solar", text("energy.solar"), value, rgb(SOLAR), 0);
            graph.link("solar", HOME, flows.used_solar);
        }
        if let Some(value) = there(total.to_grid) {
            graph.node("grid_return", text("energy.grid"), value, rgb(grid_out(self.dark)), 1);
            some(&mut graph, "battery", "grid_return", flows.battery_to_grid);
            some(&mut graph, "solar", "grid_return", flows.solar_to_grid);
        }
        graph
    }

    fn side_color(&self, side: &str) -> Rgb {
        match side {
            "battery" => BATTERY_OUT,
            "battery_in" => BATTERY_IN,
            "grid" => GRID_IN,
            "solar" => SOLAR,
            _ => grid_out(self.dark),
        }
    }

    /// Shows each source of the energy as its own node.
    fn energy_apart(&self, energy: &Energy, joined: Graph) -> Graph {
        let mut graph = Graph::default();
        let mut sides: HashMap<&str, Vec<Side>> = HashMap::new();
        sides.insert(HOME, vec![Side { id: HOME.into(), values: None, ways: None }]);
        let series = |ids: &[&str]| -> BTreeMap<i64, f64> { energy.joined(ids).into_iter().map(|(at, v)| (at as i64, v)).collect() };
        for (side, kind, outward) in SIDES {
            if energy.of(kind).count() < 2 {
                graph.nodes.extend(joined.nodes.iter().filter(|n| n.id == side).cloned());
                sides.insert(side, vec![Side { id: side.into(), values: None, ways: None }]);
                continue;
            }
            let mut list = vec![];
            for (index, source) in energy.of(kind).enumerate() {
                let ids = if outward { &source.to } else { &source.from };
                let Some(first) = ids.first() else { continue };
                let id = format!("{side}:{first}");
                let values = series(&ids.iter().map(String::as_str).collect::<Vec<_>>());
                let color = rgb(shade(self.side_color(side), index, self.dark));
                let node = graph.node(id.clone(), self.side_label(energy, source, first, outward), values.values().sum(), color, usize::from(outward));
                node.group = Some(side);
                node.entity = if ids.len() == 1 { self.entity_of(first) } else { None };
                let ways = source.ways.as_ref().map(|ways| {
                    let way = |index: usize| ways[index].as_deref().map(|id| series(&[id])).unwrap_or_default();
                    if outward { vec![("grid", way(0)), ("solar", way(1))] } else { vec![(HOME, way(2)), ("grid_return", way(3))] }
                });
                list.push(Side { id, values: Some(values), ways });
            }
            sides.insert(side, list);
        }
        let shares = |side: &str, at: i64| -> Parts {
            let own = sides[side].iter().filter(|s| s.ways.is_none());
            own.map(|s| (s.id.clone(), s.values.as_ref().map_or(1.0, |v| v.get(&at).copied().unwrap_or(0.0)))).collect()
        };
        for link in joined.links {
            let (source, target) = (link.source.as_str(), link.target.as_str());
            let is_split = |side: &str| sides[side].first().is_none_or(|s| s.id != side);
            if !is_split(source) && !is_split(target) {
                graph.links.push(link);
                continue;
            }
            let mut links = vec![];
            for (at, _, flows) in &energy.steps {
                let at = *at as i64;
                let mut flow = way(flows, source, target);
                // Batteries that measure this themselves have their own links.
                for (side, other) in [(source, target), (target, source)] {
                    for (one, ways) in sides[side].iter().filter_map(|s| Some((s, s.ways.as_ref()?))) {
                        let value = ways.iter().find(|w| w.0 == other).and_then(|w| w.1.get(&at)).map_or(0.0, |v| v.max(0.0));
                        flow -= value;
                        let own = [(one.id.clone(), 1.0)];
                        if side == source {
                            split(&mut links, value, &own, &shares(target, at));
                        } else {
                            split(&mut links, value, &shares(source, at), &own);
                        }
                    }
                }
                split(&mut links, flow, &shares(source, at), &shares(target, at));
            }
            graph.links.extend(links);
        }
        graph
    }

    /// The meters and flows of the power, and what batteries have measured.
    fn power_flows(&self, energy: &Energy) -> (Meters, Flows, Option<[f64; 4]>) {
        let watts = |id: &str| self.watts(id).unwrap_or(0.0);
        let rates = |kind: Kind| -> Vec<f64> { energy.of(kind).filter_map(|s| s.rate.as_deref()).map(watts).collect() };
        let above = |values: &[f64]| values.iter().map(|v| v.max(0.0)).sum::<f64>();
        let (grid, solar) = (rates(Kind::Grid), rates(Kind::Solar));
        let there = |values: &[f64], sum: f64| (!values.is_empty()).then_some(sum);
        let battery: f64 = energy.of(Kind::Battery).filter(|s| s.ways.is_none()).filter_map(|s| s.rate.as_deref()).map(watts).sum();
        let ways = energy.of(Kind::Battery).any(|s| s.ways.is_some()).then(|| {
            let way = |index: usize| energy.of(Kind::Battery).filter_map(|s| s.way_rates[index].as_deref()).map(|id| watts(id).max(0.0)).sum();
            std::array::from_fn(way)
        });
        let returned: f64 = grid.iter().map(|v| (-v).max(0.0)).sum();
        let meters = Meters {
            from_grid: there(&grid, above(&grid)),
            to_grid: there(&grid, returned),
            solar: there(&solar, above(&solar)),
            to_battery: Some((-battery).max(0.0)),
            from_battery: Some(battery.max(0.0)),
            home: energy.of(Kind::Home).find_map(|s| s.rate.as_deref()).and_then(|id| self.watts(id)),
        };
        let mut flows = Flows::of(&meters, ways, meters.home);
        flows.used_total = flows.used_total.max(0.0);
        let [grid_in, solar_in, home_out, grid_back] = ways.unwrap_or_default();
        let total = Meters {
            to_battery: meters.to_battery.map(|v| v + grid_in + solar_in),
            from_battery: meters.from_battery.map(|v| v + home_out + grid_back),
            ..meters
        };
        (total, flows, ways)
    }

    /// Shows each source of the power as its own node.
    fn power_apart(&self, energy: &Energy, joined: Graph, home: &Node, measured: Option<[f64; 4]>) -> Graph {
        let mut graph = Graph::default();
        let watts = |id: &Option<String>| id.as_deref().and_then(|id| self.watts(id)).unwrap_or(0.0);
        let is_split = |kind: Kind| energy.of(kind).filter(|s| s.rate.is_some()).count() > 1;
        let mut shares: HashMap<&str, Parts> = HashMap::from([(HOME, vec![(HOME.to_string(), 1.0)])]);
        // Links of batteries that know their ways: from, to, number of the way.
        let mut exact: Vec<(&str, String, &str, f64)> = vec![];
        for (side, kind, outward) in SIDES {
            if !is_split(kind) {
                graph.nodes.extend(joined.nodes.iter().filter(|n| n.id == side).cloned());
                shares.insert(side, vec![(side.into(), 1.0)]);
                continue;
            }
            let mut parts = vec![];
            for (index, source) in energy.of(kind).enumerate() {
                let ways = source.ways.is_some().then(|| if outward { [(0, "grid"), (1, "solar")] } else { [(2, HOME), (3, "grid_return")] });
                let ids: Vec<&String> = match ways {
                    Some(ways) => ways.iter().filter_map(|w| source.way_rates[w.0].as_ref()).collect(),
                    None => source.rate.iter().collect(),
                };
                let Some(first) = ids.first().copied() else { continue };
                let value = match ways {
                    Some(ways) => ways.iter().map(|w| watts(&source.way_rates[w.0]).max(0.0)).sum(),
                    None => watts(&source.rate) * if outward { -1.0 } else { 1.0 },
                };
                if value <= 0.0 {
                    continue;
                }
                let id = format!("{side}:{first}");
                let color = rgb(shade(self.side_color(side), index, self.dark));
                let node = graph.node(id.clone(), self.side_label(energy, source, first, outward), value, color, usize::from(outward));
                node.group = Some(side);
                node.entity = if ids.len() == 1 { self.entity_of(first) } else { None };
                match ways {
                    Some(ways) => exact.extend(ways.map(|(way, other)| (side, id.clone(), other, watts(&source.way_rates[way]).max(0.0)))),
                    None => parts.push((id, value)),
                }
            }
            shares.insert(side, parts);
        }
        if is_split(Kind::Battery) {
            // One battery can charge another one.
            let sum = |side: &str| shares[side].iter().map(|p| p.1).sum::<f64>();
            split(&mut graph.links, sum("battery").min(sum("battery_in")), &shares["battery"], &shares["battery_in"]);
            for (side, id, other, value) in exact {
                let own = [(id, 1.0)];
                if side == "battery" {
                    split(&mut graph.links, value, &own, &shares[other]);
                } else {
                    split(&mut graph.links, value, &shares[other], &own);
                }
            }
        }
        let nodes: Vec<Node> = std::iter::once(home).chain(&joined.nodes).filter(|n| n.value > 0.0).cloned().collect();
        for (source, target, value) in fill(&nodes, &joined.links) {
            let (source, target) = (nodes[source].id.as_str(), nodes[target].id.as_str());
            let way = match (source, target) {
                ("grid", "battery_in") => Some(0),
                ("solar", "battery_in") => Some(1),
                ("battery", HOME) => Some(2),
                ("battery", "grid_return") => Some(3),
                _ => None,
            };
            let known = way.filter(|_| is_split(Kind::Battery)).and_then(|way| Some(measured?[way])).unwrap_or(0.0);
            split(&mut graph.links, value - known, &shares[source], &shares[target]);
        }
        graph
    }

    fn sankey_electric(&self, card: &Value, energy: &Energy, live: bool) -> Graph {
        let (total, flows, measured) = if live { self.power_flows(energy) } else { (energy.total, energy.flows, None) };
        let mut graph = Graph::default();
        graph.node(HOME, self.home_label(energy), flows.used_total.max(0.0), rgb(PRIMARY), 1);
        let mut sources = self.sankey_sources(&total, &flows, !live);
        if !self.joins(card, card["combine_default"] != false) {
            sources = if live { self.power_apart(energy, sources, &graph.nodes[0], measured) } else { self.energy_apart(energy, sources) };
        }
        graph.nodes.append(&mut sources.nodes);
        graph.links.append(&mut sources.links);
        let floor = if live { 1.0 } else { 0.0 };
        let plan = Plan { devices: energy.devices.clone(), live, root: HOME, total: flows.used_total.max(0.0), floor, whole: live };
        let value = |id: &str| if live { self.watts(id) } else { energy.growth(id) }.unwrap_or(0.0);
        self.sankey_devices(&mut graph, card, energy, &plan, &value);
        graph
    }

    fn sankey_total(&self, card: &Value, energy: &Energy, kind: Kind) -> Graph {
        let store = self.context.store;
        let (color, name) = resource(kind);
        let value = |id: &str| energy.growth(id).unwrap_or(0.0);
        let devices = adopt(own_devices(energy, kind), |d| value(&d.id) > 0.0);
        let used: f64 = devices.iter().filter(|d| d.parent.is_none()).map(|d| value(&d.id)).sum();
        let supply: f64 = energy.of(kind).map(|s| energy.sum(&s.from)).sum();
        let total = used.max(supply).max(0.0);
        let mut graph = Graph::default();
        graph.node(HOME, store.home_name.clone(), total, rgb(PRIMARY), 1);
        if energy.of(kind).count() > 1 && self.joins(card, false) {
            graph.node("source", format::text(store, name), supply, rgb(color), 0);
            graph.link("source", HOME, supply);
        } else {
            for source in energy.of(kind) {
                let (Some(meter), value) = (source.from.first(), energy.sum(&source.from)) else { continue };
                let id = format!("source-{meter}");
                graph.node(id.clone(), source.name.clone().unwrap_or_else(|| energy.label(store, meter)), value, rgb(color), 0);
                graph.link(&id, HOME, value);
            }
        }
        let plan = Plan { devices, live: false, root: HOME, total, floor: 0.0, whole: false };
        self.sankey_devices(&mut graph, card, energy, &plan, &value);
        graph
    }

    /// The unit in which the gas flows. Water has a unit that is always the same.
    fn flow_unit(&self, energy: &Energy, kind: Kind) -> Option<&str> {
        let ids = energy.of(kind).filter_map(|s| s.rate.as_ref()).chain(own_devices(energy, kind).iter().filter_map(|d| d.rate.as_ref()));
        let mut units = ids.filter_map(|id| self.context.store.get(id)?.attr_str("unit_of_measurement"));
        units.next().filter(|_| kind == Kind::Gas)
    }

    fn sankey_now(&self, card: &Value, energy: &Energy, kind: Kind) -> Graph {
        let store = self.context.store;
        let (color, name) = resource(kind);
        let unit = self.flow_unit(energy, kind);
        let flow = |id: &str| -> Option<f64> {
            let entity = store.get(id)?;
            let value = entity.state.trim().parse::<f64>().ok().filter(|v| v.is_finite())?;
            let own = entity.attr_str("unit_of_measurement").and_then(litres).unwrap_or(1.0);
            Some(value * own / unit.and_then(litres).unwrap_or(1.0))
        };
        let value = |id: &str| flow(id).unwrap_or(0.0);
        let sources: Vec<&String> = energy.of(kind).filter_map(|s| s.rate.as_ref()).filter(|id| flow(id).is_some()).collect();
        let devices = adopt(own_devices(energy, kind), |d| d.rate.as_deref().is_some_and(|id| value(id) > 0.0));
        let total: f64 = if sources.is_empty() {
            devices.iter().filter(|d| d.parent.is_none()).filter_map(|d| d.rate.as_deref()).map(|id| value(id).max(0.0)).sum()
        } else {
            sources.iter().map(|id| value(id).max(0.0)).sum()
        };
        let mut graph = Graph::default();
        let mut root = HOME;
        if sources.len() > 1 && self.joins(card, false) {
            root = "source";
            graph.node(root, format::text(store, name), total, rgb(color), 0);
        } else if let [id] = sources[..] {
            root = id;
            graph.node(root, energy.label(store, id), total, rgb(color), 0).entity = Some(id.clone());
        } else {
            for id in sources.iter().filter(|id| value(id) > 0.0) {
                let node = format!("source-{id}");
                graph.node(node.clone(), energy.label(store, id), value(id), rgb(color), 0).entity = Some((*id).clone());
                graph.link(&node, HOME, None);
            }
            graph.node(HOME, store.home_name.clone(), total, rgb(PRIMARY), 1);
        }
        let water = kind == Kind::Water;
        let plan = Plan { devices, live: true, root, total, floor: if water { 1.0 } else { total * SMALL }, whole: water };
        self.sankey_devices(&mut graph, card, energy, &plan, &value);
        graph
    }

    fn sankey_number(&self, flow: Flow, energy: &Energy, value: f64) -> String {
        let locale = &self.context.store.locale;
        let number = |value: f64, digits: usize, unit: &str| format::with_unit(format::rounded(value, 0, digits, locale), unit, locale);
        let digits = if value < 0.1 { 3 } else { 2 };
        match flow {
            Flow::Energy => number(value, digits, "kWh"),
            Flow::Power => self.short_power(value),
            Flow::Total(Kind::Gas) => number(value, digits, &energy.gas_unit),
            Flow::Total(_) => number(value, digits, &energy.water_unit),
            Flow::Now(kind) => match self.flow_unit(energy, kind) {
                Some(unit) => number(value, digits, unit),
                None if self.context.store.imperial => number(value / GALLON, 1, "gal/min"),
                None => number(value, 1, "L/min"),
            },
        }
    }

    fn is_vertical(&self, card: &Value) -> bool {
        match card["layout"].as_str() {
            Some("vertical") => true,
            Some("horizontal") => false,
            _ => self.context.width <= NARROW || (self.height > 0.0 && self.height + HEADER <= LOW),
        }
    }
}

/// What comes from a source, and what goes into it. The order is that of the nodes.
const SIDES: [(&str, Kind, bool); 5] = [
    ("battery", Kind::Battery, false),
    ("battery_in", Kind::Battery, true),
    ("grid", Kind::Grid, false),
    ("solar", Kind::Solar, false),
    ("grid_return", Kind::Grid, true),
];

fn way(flows: &Flows, source: &str, target: &str) -> f64 {
    match (source, target) {
        ("battery", HOME) => flows.used_battery,
        ("grid", HOME) => flows.used_grid,
        ("solar", HOME) => flows.used_solar,
        ("grid", _) => flows.grid_to_battery,
        ("solar", "battery_in") => flows.solar_to_battery,
        ("battery", _) => flows.battery_to_grid,
        _ => flows.solar_to_grid,
    }
}

fn resource(kind: Kind) -> (Rgb, &'static str) {
    if kind == Kind::Gas { (GAS, "energy.gas") } else { (WATER, "energy.water") }
}

fn own_devices(energy: &Energy, kind: Kind) -> &[Device] {
    if kind == Kind::Gas { &energy.gas_devices } else { &energy.water_devices }
}

/// Litres per minute in a unit.
pub(crate) fn litres(unit: &str) -> Option<f64> {
    Some(match unit {
        "m³/h" => 1000.0 / 60.0,
        "m³/min" => 1000.0,
        "m³/s" => 60000.0,
        "ft³/min" => 28.316_846_592,
        "L/h" => 1.0 / 60.0,
        "L/min" => 1.0,
        "L/s" => 60.0,
        "gal/h" => GALLON / 60.0,
        "gal/min" => GALLON,
        "gal/d" => GALLON / 1440.0,
        "mL/s" => 0.06,
        _ => return None,
    })
}

impl Flow {
    fn graph(self, ui: &Builder, card: &Value, energy: &Energy) -> Graph {
        match self {
            Flow::Energy => ui.sankey_electric(card, energy, false),
            Flow::Power => ui.sankey_electric(card, energy, true),
            Flow::Total(kind) => ui.sankey_total(card, energy, kind),
            Flow::Now(kind) => ui.sankey_now(card, energy, kind),
        }
    }
}

impl Card for Flow {
    fn masonry_size(&self, _ui: &Builder, _card: &Value) -> f32 {
        5.0
    }

    fn grid_size(&self, _card: &Value) -> GridSize {
        GridSize { columns: Some(12), rows: Some(6), min_columns: 6, min_rows: 2 }
    }

    fn height(&self, ui: &mut Builder, card: &Value, _width: f32) -> f32 {
        if ui.is_vertical(card) { 500.0 } else { 400.0 }
    }

    fn draw(&self, ui: &mut Builder, card: &Value, area: Rect) {
        let Some(energy) = ui.energy_or_notice(card, area) else { return };
        let mut canvas = Canvas::default();
        let mut top = ui.energy_title(&mut canvas, card, &[], area.w);
        if card["title"].is_string() {
            top += GAP;
        }
        let place = Rect { x: PADDING, y: top, w: (area.w - 2.0 * PADDING).max(1.0), h: (area.h - top - PADDING).max(1.0) };
        let graph = self.graph(ui, card, energy);
        let store = ui.context.store;
        if !graph.nodes.iter().any(|n| n.value > 0.0) {
            let live = matches!(self, Flow::Power | Flow::Now(_));
            let text = format::text(store, if live { "energy.no_data" } else { "energy.no_data_period" });
            for (index, line) in wrap(text, 14.0, place.w).iter().enumerate() {
                canvas.text(line, place.x, place.y + 22.4 * (index as f32 + 0.5), 14.0, ui.palette.text, false, Align::Left);
            }
            return ui.canvas(area, canvas, true, 0.0, quiet());
        }
        let sankey = Sankey::new(graph.nodes, &graph.links, (place.w, place.h), ui.is_vertical(card));
        let key = chart_touch::key(card, 0);
        let spot = ui.probed(&key).and_then(|at| sankey.at(at));
        let values = flag(&card["show_values"], false);
        let mut drawing = Canvas::default();
        sankey.draw(&mut drawing, |v| values.then(|| ui.sankey_number(*self, energy, v)), ui.palette.text, ui.palette.card, spot);
        let tip = spot.map(|spot| {
            let (first, value) = match spot {
                Spot::Node(node) => (Line::dot(sankey.nodes[node].color, sankey.nodes[node].label.clone()), sankey.nodes[node].value),
                Spot::Band(band) => {
                    let (from, to, value) = sankey.band(band);
                    (Line::plain(format!("{from} → {to}")), value)
                }
            };
            Tip { place: Place::Free, marks: Canvas::default(), lines: vec![first, Line::plain(ui.sankey_number(*self, energy, value))] }
        });
        let inside = Rect { x: area.x + place.x, y: area.y + place.y, ..place };
        ui.canvas(area, canvas, true, 0.0, quiet());
        ui.still(inside, |ui| ui.canvas(inside, drawing, false, 0.0, quiet()));
        ui.probe(&key, inside, tip);
        let mut touches = Canvas::default();
        for (bar, entity) in sankey.entities() {
            touches.hit(bar, -1.0, Press::Details(entity.to_string()));
        }
        if !touches.hits.is_empty() {
            ui.still(inside, |ui| ui.canvas(inside, touches, false, 0.0, quiet()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::energy_cards::tests::{store, texts, view};
    use crate::store::Store;
    use serde_json::json;

    /// Two solar panels, two batteries of which one knows its ways, and devices.
    fn event() -> Value {
        let row = |v: f64| json!([{"start": 0, "change": v}, {"start": 3_600_000, "change": v}]);
        json!({
            "preferences": {
                "energy_sources": [
                    {"type": "grid", "stat_energy_from": "t:in", "stat_energy_to": "t:out", "stat_rate": "sensor.grid"},
                    {"type": "solar", "stat_energy_from": "t:roof", "name": "Roof", "stat_rate": "sensor.roof"},
                    {"type": "solar", "stat_energy_from": "t:shed", "name": "Shed", "stat_rate": "sensor.shed"},
                    {"type": "battery", "stat_energy_from": "t:bo", "stat_energy_to": "t:bi", "name": "Old", "stat_rate": "sensor.old"},
                    {"type": "battery", "stat_energy_from_solar": "t:sb", "stat_energy_to_home": "t:bh", "name": "New", "stat_rate": "sensor.new",
                     "power_config": {"stat_rate_from_solar": "sensor.new_in", "stat_rate_to_home": "sensor.new_out"}},
                    {"type": "water", "stat_energy_from": "t:water", "stat_rate": "sensor.water"},
                    {"type": "gas", "stat_energy_from": "t:gas", "stat_rate": "sensor.gas"},
                ],
                "device_consumption": [
                    {"stat_consumption": "sensor.heat", "name": "Heating", "stat_rate": "sensor.heat_w"},
                    {"stat_consumption": "sensor.pump", "name": "Pump", "included_in_stat": "sensor.heat"},
                    {"stat_consumption": "sensor.oven", "name": "Oven"},
                    {"stat_consumption": "sensor.tv", "name": "TV"},
                    {"stat_consumption": "sensor.bell", "name": "Bell"},
                    {"stat_consumption": "sensor.lock", "name": "Lock"},
                ],
                "device_consumption_water": [{"stat_consumption": "t:shower", "name": "Shower", "stat_rate": "sensor.shower"}],
                "device_consumption_gas": [{"stat_consumption": "t:boiler", "name": "Boiler", "stat_rate": "sensor.boiler"}],
            },
            "statistics": {
                "t:in": row(4.0), "t:out": row(1.0), "t:roof": row(3.0), "t:shed": row(1.0), "t:bo": row(0.5), "t:bi": row(1.0), "t:sb": row(0.5), "t:bh": row(1.0),
                "t:water": row(10.0), "t:shower": row(6.0), "t:gas": row(1.0), "t:boiler": row(2.0),
                "sensor.heat": row(3.0), "sensor.pump": row(1.0), "sensor.oven": row(1.0), "sensor.tv": row(0.5), "sensor.bell": row(0.001), "sensor.lock": row(0.002),
            },
            "rooms": {"sensor.heat": "Cellar", "sensor.oven": "Kitchen", "sensor.tv": "Garage"},
            "floors": {"Cellar": ["Below", -1], "Kitchen": ["Ground", 0]},
        })
    }

    fn sample() -> (Store, f64) {
        let (mut store, now) = store();
        let range = store.energy.values().next().unwrap().as_ref().unwrap().range;
        store.energy.insert(range.feed(), Ok(Energy::parse(range, &event())));
        store.home_name = "Villa".into();
        let state = |s: &str, unit: &str| json!({"s": s, "a": {"unit_of_measurement": unit}});
        store.apply_states(&json!({"a": {
            "sensor.heat": state("1", "kWh"), "sensor.pump": state("1", "kWh"), "sensor.oven": state("1", "kWh"), "sensor.tv": state("1", "kWh"),
            "sensor.grid": state("-0.5", "kW"), "sensor.roof": state("2", "kW"), "sensor.shed": state("500", "W"), "sensor.old": state("-300", "W"),
            "sensor.new_in": state("200", "W"), "sensor.new_out": state("100", "W"), "sensor.heat_w": state("1.2", "kW"),
            "sensor.water": state("0.6", "m³/h"), "sensor.shower": state("6", "L/min"), "sensor.gas": state("1.5", "m³/h"), "sensor.boiler": state("20", "L/min"),
        }}));
        (store, now)
    }

    fn graph(flow: Flow, card: &Value) -> Graph {
        let (store, now) = sample();
        let mut ui = Builder::new(&store, 800.0, true, now);
        let energy = ui.energy_now(card).unwrap();
        flow.graph(&ui, card, energy)
    }

    fn value(graph: &Graph, id: &str) -> f64 {
        let node = graph.nodes.iter().find(|n| n.id == id).unwrap_or_else(|| panic!("{id}"));
        (node.value * 1000.0).round() / 1000.0
    }

    /// What comes into a node, and what goes out of it.
    fn sums(graph: &Graph, id: &str) -> (f64, f64) {
        let sum = |own: &dyn Fn(&Link) -> bool| (graph.links.iter().filter(|l| own(l)).filter_map(|l| l.value).sum::<f64>() * 1000.0).round() / 1000.0;
        (sum(&|l| l.target == id), sum(&|l| l.source == id))
    }

    #[test]
    fn devices_are_in_rooms_and_on_floors() {
        let all = graph(Flow::Energy, &json!({}));
        assert_eq!(value(&all, HOME), 14.0);
        let floors: Vec<&str> = all.nodes.iter().filter(|n| n.index == 2).map(|n| n.label.as_str()).collect();
        assert_eq!(floors, ["Ground", "Below"]);
        // The garage is on no floor.
        assert!(all.links.contains(&Link::new(HOME, "area_Garage", Some(1.0))) && all.links.contains(&Link::new("floor_Ground", "area_Kitchen", Some(2.0))));
        assert_eq!((value(&all, "untracked_sensor.heat"), value(&all, "other_home")), (4.0, 0.006));
        assert_eq!(value(&all, "untracked"), 4.994);
        let index = |id: &str| all.nodes.iter().find(|n| n.id == id).unwrap().index;
        assert_eq!((index("sensor.heat"), index("sensor.pump"), index("sensor.oven"), index("untracked")), (4, 5, 5, 5));

        let plain = graph(Flow::Energy, &json!({"group_by_floor": false, "group_by_area": false, "max_devices": 2}));
        assert!(plain.nodes.iter().all(|n| n.index != 2 && n.index != 3));
        // Two are hidden, since a single one would be shown with its name.
        assert_eq!((value(&plain, "sensor.heat"), value(&plain, "other_home")), (6.0, 3.006));
        assert!(!plain.nodes.iter().any(|n| n.id == "sensor.oven"));
    }

    #[test]
    fn sources_apart_add_up() {
        let all = graph(Flow::Energy, &json!({"combine_sources": false}));
        let label = |id: &str| all.nodes.iter().find(|n| n.id == id).unwrap().label.clone();
        assert_eq!([label("solar:t:shed"), label("battery:t:bh"), label("battery_in:t:bi")], ["Shed", "New discharged", "Old charged"]);
        for id in ["solar:t:roof", "solar:t:shed", "battery:t:bo", "battery:t:bh"] {
            assert_eq!(sums(&all, id).1, value(&all, id), "{id}");
        }
        for id in ["battery_in:t:bi", "battery_in:t:sb", "grid_return", HOME] {
            assert_eq!(sums(&all, id).0, value(&all, id), "{id}");
        }
        // The new battery only gets what it has measured.
        assert!(!all.links.iter().any(|l| l.source == "grid" && l.target == "battery_in:t:sb"));
    }

    #[test]
    fn power_is_what_the_sensors_show() {
        for card in [json!({}), json!({"combine_sources": false})] {
            let now = graph(Flow::Power, &card);
            // 2500 from the sun and 100 from a battery, without what is stored and sold.
            assert_eq!(value(&now, HOME), 1600.0);
            assert_eq!((value(&now, "sensor.heat_w"), value(&now, "untracked"), value(&now, "grid_return")), (1200.0, 400.0, 500.0));
            assert_eq!((sums(&now, HOME).0, sums(&now, "grid_return").0), (1600.0, 500.0));
            assert!(!now.nodes.iter().any(|n| n.id == "grid"));
        }
        let apart = graph(Flow::Power, &json!({"combine_sources": false}));
        assert_eq!((value(&apart, "solar:sensor.shed"), value(&apart, "battery_in:sensor.old"), value(&apart, "battery:sensor.new_out")), (500.0, 300.0, 100.0));
    }

    #[test]
    fn water_and_gas() {
        let water = graph(Flow::Total(Kind::Water), &json!({}));
        assert_eq!((value(&water, HOME), value(&water, "t:shower"), value(&water, "untracked")), (20.0, 12.0, 8.0));
        // Devices can have more than the meter.
        assert_eq!(value(&graph(Flow::Total(Kind::Gas), &json!({})), HOME), 4.0);
        let water = graph(Flow::Now(Kind::Water), &json!({}));
        assert_eq!((value(&water, "sensor.water"), value(&water, "untracked")), (10.0, 4.0));
        let gas = graph(Flow::Now(Kind::Gas), &json!({}));
        assert_eq!((value(&gas, "sensor.gas"), value(&gas, "sensor.boiler")), (1.5, 1.2));
    }

    #[test]
    fn devices_skip_parents_without_a_value() {
        let device = |id: &str, parent: Option<&str>| Device { id: id.into(), name: None, parent: parent.map(Into::into), rate: None };
        let list = [device("a", None), device("b", Some("a")), device("c", Some("b")), device("x", Some("y")), device("y", Some("x"))];
        let parents: Vec<_> = adopt(&list, |d| d.id != "b" && d.id != "y").into_iter().map(|d| d.parent).collect();
        assert_eq!(parents[..3], [None, Some("a".to_string()), Some("a".to_string())]);
        let tree = Tree { devices: &list, values: vec![Some(1.0); 5], shown: vec![true, false, true, true, false] };
        assert_eq!((tree.parent(2), tree.parent(3)), (Some(0), None));
    }

    #[test]
    fn all_cards_are_drawn() {
        let (store, now) = sample();
        for (name, shown) in [
            ("energy", "14 kWh"), ("power", "1.6 kW"), ("water", "20 L"), ("gas", "4 m³"), ("water-flow", "10 L/min"), ("gas-flow", "1.5 m³/h"),
        ] {
            for layout in ["vertical", "horizontal"] {
                let texts = texts(&view(&store, now, json!({"type": format!("{name}-sankey"), "layout": layout, "show_values": true, "title": "Flow"}))).join(" ");
                assert!(texts.contains("Flow") && texts.contains(shown), "{name}: {texts}");
            }
        }
        // Small screens get the upright one.
        let vertical = |width: f32, height: f32, card: Value| Builder::new(&store, width, true, now).height(height).is_vertical(&card);
        assert!(vertical(800.0, 424.0, json!({})) && vertical(400.0, 800.0, json!({})) && !vertical(1000.0, 700.0, json!({})));
        assert!(!vertical(400.0, 400.0, json!({"layout": "horizontal"})));
    }

    #[test]
    fn nothing_to_show() {
        let (mut store, now) = sample();
        let range = store.energy.values().next().unwrap().as_ref().unwrap().range;
        store.energy.insert(range.feed(), Ok(Energy::parse(range, &json!({"preferences": {}}))));
        assert!(texts(&view(&store, now, json!({"type": "gas-sankey"}))).join(" ").contains("no data for this period"));
        assert!(texts(&view(&store, now, json!({"type": "power-sankey"}))).join(" ").contains("no data to show"));
    }
}
