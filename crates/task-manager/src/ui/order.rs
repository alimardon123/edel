//! Which rows the list shows, and in which order. Numbers move all the
//! time, so rows are sorted by a smoothed value and stay where they are
//! while the pointer is over the list: a row must not slip away from under
//! a click. Plain data, tested without a window.

use std::collections::{HashMap, HashSet};

use crate::apps;
use crate::model::{Group, Section, Usage};
use crate::sampler::Target;

/// A column of the list, which is also what it is sorted by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Column {
    Name,
    Processor,
    Memory,
    Disk,
    Network,
    Graphics,
}

/// Every column, in the order shown.
pub const COLUMNS: [Column; 6] = [
    Column::Name,
    Column::Processor,
    Column::Memory,
    Column::Disk,
    Column::Network,
    Column::Graphics,
];

impl Column {
    /// Its name in the settings file.
    pub fn key(self) -> &'static str {
        match self {
            Column::Name => "name",
            Column::Processor => "processor",
            Column::Memory => "memory",
            Column::Disk => "disk",
            Column::Network => "network",
            Column::Graphics => "graphics",
        }
    }

    pub fn of_key(key: &str) -> Column {
        let found = COLUMNS.into_iter().find(|c| c.key() == key);
        found.unwrap_or(Column::Processor)
    }
}

/// How the list is sorted; names start at A and numbers at the largest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sorted {
    pub by: Column,
    pub reversed: bool,
    /// One list, whatever category each row is in.
    pub together: bool,
}

impl Sorted {
    /// As a person asks for it: by a number it is one list, so the largest
    /// is on top whatever it is; by name each category keeps its own, to
    /// find an app.
    pub fn by(by: Column) -> Sorted {
        Sorted {
            by,
            reversed: false,
            together: by != Column::Name,
        }
    }

    /// Each category sorted by itself, as the window opens.
    pub fn in_categories(by: Column) -> Sorted {
        Sorted {
            together: false,
            ..Sorted::by(by)
        }
    }

    /// After a click on the header of `column`: the same one again turns
    /// the list round.
    pub fn clicked(self, column: Column) -> Sorted {
        let asked = Sorted::by(column);
        match (self.by, self.together) == (column, asked.together) {
            true => Sorted {
                reversed: !self.reversed,
                ..self
            },
            false => asked,
        }
    }
}

/// One row, with its places in the sample's groups.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    /// A section's name and how many groups it has.
    Heading(Section, usize),
    Group(usize),
    Process(usize, usize),
}

impl Row {
    /// What the row stands for; none for a heading.
    pub fn target(self, groups: &[Group]) -> Option<Target> {
        match self {
            Row::Heading(..) => None,
            Row::Group(g) => Some(Target::Group(groups.get(g)?.key.clone())),
            Row::Process(g, p) => Some(Target::Process(groups.get(g)?.processes.get(p)?.id)),
        }
    }
}

/// The part a new reading has in a smoothed value.
const FRESH: f64 = 0.4;

/// The smoothed values, and each row's place by them.
#[derive(Default)]
pub struct Order {
    values: HashMap<Target, [f64; 5]>,
    places: HashMap<Target, usize>,
    /// Whether the rows are one list, not in their sections.
    together: bool,
}

impl Order {
    /// Takes a new reading. `hold` keeps every row where it is; one that is
    /// new goes to the end until the hold ends.
    pub fn take(&mut self, groups: &[Group], sorted: Sorted, hold: bool) {
        let mut values = HashMap::with_capacity(self.values.len());
        let mut add = |target: Target, usage: &Usage| {
            let now = numbers(usage);
            let smooth = match self.values.get(&target) {
                Some(old) => std::array::from_fn(|i| old[i] + (now[i] - old[i]) * FRESH),
                None => now,
            };
            values.insert(target, smooth);
        };
        for group in groups {
            add(Target::Group(group.key.clone()), &group.usage);
            for process in &group.processes {
                add(Target::Process(process.id), &process.usage);
            }
        }
        self.values = values;
        if !hold {
            self.sort(groups, sorted);
        }
    }

    /// Puts every row in its place.
    pub fn sort(&mut self, groups: &[Group], sorted: Sorted) {
        self.together = sorted.together;
        let mut rows: Vec<(Target, [f64; 5], String, i32)> = Vec::new();
        for group in groups {
            let target = Target::Group(group.key.clone());
            rows.push((
                target.clone(),
                self.value(&target),
                group.name.to_lowercase(),
                0,
            ));
            for process in &group.processes {
                let target = Target::Process(process.id);
                let value = self.value(&target);
                let name = apps::program(&process.identity).to_lowercase();
                rows.push((target, value, name, process.id.pid));
            }
        }
        let number = COLUMNS.iter().position(|c| *c == sorted.by).unwrap_or(0);
        rows.sort_by(|a, b| {
            let names = a.2.cmp(&b.2).then(a.3.cmp(&b.3));
            let order = match number.checked_sub(1) {
                Some(i) => b.1[i].total_cmp(&a.1[i]),
                None => names,
            };
            let order = if sorted.reversed {
                order.reverse()
            } else {
                order
            };
            order.then(names)
        });
        let places = rows.into_iter().enumerate();
        self.places = places.map(|(at, (target, ..))| (target, at)).collect();
    }

    fn value(&self, target: &Target) -> [f64; 5] {
        self.values.get(target).copied().unwrap_or_default()
    }

    fn place(&self, target: &Target) -> usize {
        self.places.get(target).copied().unwrap_or(usize::MAX)
    }

    /// The rows for `groups`: those whose name, or the name of one of whose
    /// processes, holds `find`, with the processes of those in `open`. A
    /// group found only by its processes shows the ones found.
    pub fn rows(&self, groups: &[Group], open: &HashSet<String>, find: &str) -> Vec<Row> {
        let find = find.trim().to_lowercase();
        let holds = |text: &str| text.to_lowercase().contains(&find);
        let mut rows = Vec::new();
        let sections = [Section::Apps, Section::Background, Section::System].map(Some);
        let parts = if self.together {
            &[None]
        } else {
            &sections[..]
        };
        for part in parts {
            let mut found: Vec<(usize, Vec<usize>)> = Vec::new();
            for (g, group) in groups.iter().enumerate() {
                if part.is_some_and(|section| group.section != section) {
                    continue;
                }
                let named = holds(&group.name) || holds(&group.note);
                let opened = open.contains(&group.key);
                let mut inside: Vec<usize> = (0..group.processes.len()).collect();
                if !named {
                    inside.retain(|p| {
                        let identity = &group.processes[*p].identity;
                        holds(&apps::program(identity)) || holds(&identity.comm)
                    });
                    if inside.is_empty() {
                        continue;
                    }
                } else if !opened {
                    inside.clear();
                }
                inside.sort_by_key(|p| self.place(&Target::Process(group.processes[*p].id)));
                found.push((g, inside));
            }
            if found.is_empty() {
                continue;
            }
            found.sort_by_key(|(g, _)| self.place(&Target::Group(groups[*g].key.clone())));
            if let Some(section) = part {
                rows.push(Row::Heading(*section, found.len()));
            }
            for (g, inside) in found {
                rows.push(Row::Group(g));
                rows.extend(inside.into_iter().map(|p| Row::Process(g, p)));
            }
        }
        rows
    }
}

/// The numbers of the columns after the name, in their order.
fn numbers(usage: &Usage) -> [f64; 5] {
    [
        f64::from(usage.processor),
        usage.memory as f64,
        usage.disk.unwrap_or(0) as f64,
        usage.received.saturating_add(usage.sent) as f64,
        f64::from(usage.graphics.unwrap_or(0.0)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Identity, Process, ProcessId};
    use std::sync::Arc;

    fn process(pid: i32, program: &str, processor: f32) -> Process {
        Process {
            id: ProcessId { pid, started: 1 },
            parent: 1,
            identity: Arc::new(Identity {
                comm: program.into(),
                argv: vec![program.into()],
                ..Identity::default()
            }),
            threads: 1,
            usage: Usage {
                processor,
                ..Usage::default()
            },
        }
    }

    fn group(name: &str, section: Section, processes: Vec<Process>) -> Group {
        let processor = processes.iter().map(|p| p.usage.processor).sum();
        Group {
            key: name.to_lowercase(),
            name: name.into(),
            note: String::new(),
            icon: None,
            section,
            usage: Usage {
                processor,
                ..Usage::default()
            },
            processes,
        }
    }

    fn sample(files: f32, web: f32) -> Vec<Group> {
        vec![
            group("Files", Section::Apps, vec![process(10, "files", files)]),
            group(
                "Web",
                Section::Apps,
                vec![process(21, "tab", web), process(20, "web", 0.0)],
            ),
            group("Desktop", Section::System, vec![process(5, "shell", 1.0)]),
        ]
    }

    fn none() -> HashSet<String> {
        HashSet::new()
    }

    #[test]
    fn numbers_start_at_the_largest_and_names_at_a() {
        let groups = sample(1.0, 5.0);
        let mut order = Order::default();
        // By a number, one list: the system's part stands among the apps.
        let mut busy = sample(1.0, 5.0);
        busy[2].usage.processor = 3.0;
        order.take(&busy, Sorted::by(Column::Processor), false);
        let expected = [Row::Group(1), Row::Group(2), Row::Group(0)];
        assert_eq!(order.rows(&busy, &none(), ""), expected);
        // By name, in its sections.
        order.sort(&groups, Sorted::by(Column::Name));
        let expected = [
            Row::Heading(Section::Apps, 2),
            Row::Group(0),
            Row::Group(1),
            Row::Heading(Section::System, 1),
            Row::Group(2),
        ];
        assert_eq!(order.rows(&groups, &none(), ""), expected);
        let sorted = Sorted::by(Column::Name).clicked(Column::Name);
        order.sort(&groups, sorted);
        assert_eq!(order.rows(&groups, &none(), "")[1], Row::Group(1));
        assert_eq!(sorted.clicked(Column::Disk), Sorted::by(Column::Disk));
    }

    #[test]
    fn a_short_spike_does_not_move_a_row_and_a_held_list_stays() {
        let sorted = Sorted::by(Column::Processor);
        let mut order = Order::default();
        order.take(&sample(1.0, 5.0), sorted, false);
        let spike = sample(10.0, 5.0);
        order.take(&spike, sorted, false);
        assert_eq!(order.rows(&spike, &none(), "")[0], Row::Group(1));
        for _ in 0..5 {
            order.take(&spike, sorted, true);
        }
        assert_eq!(order.rows(&spike, &none(), "")[0], Row::Group(1));
        order.take(&spike, sorted, false);
        assert_eq!(order.rows(&spike, &none(), "")[0], Row::Group(0));
    }

    #[test]
    fn an_open_group_shows_its_processes_and_a_search_finds_them() {
        let groups = sample(1.0, 5.0);
        let mut order = Order::default();
        order.take(&groups, Sorted::by(Column::Processor), false);
        let open = HashSet::from(["web".to_string()]);
        let rows = order.rows(&groups, &open, "WEB ");
        let expected = [Row::Group(1), Row::Process(1, 0), Row::Process(1, 1)];
        assert_eq!(rows, expected);
        let rows = order.rows(&groups, &none(), "tab");
        assert_eq!(rows, [Row::Group(1), Row::Process(1, 0)]);
        assert!(order.rows(&groups, &none(), "nothing").is_empty());
    }
}
