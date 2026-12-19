//! Keyboard layouts (roadmap M5.21): `region.keyboard`, one layout or
//! several, each with a variant if wanted, written as xkb names them:
//! `"de"`, `"us,ru"`, `"de(nodeadkeys),us"`. The settings check refuses a
//! layout or variant xkeyboard-config lacks when its list is on the
//! machine (the desktop image has it); without the list only the spelling
//! is checked. The compositor hands the layouts to xkb, and Super+Space
//! (`next_keyboard_layout`) goes to the next one.

use std::collections::BTreeSet;

/// xkeyboard-config's list of layouts and variants, the one the settings
/// check reads.
pub const RULES: &str = "/usr/share/X11/xkb/rules/base.lst";

/// xkb holds at most four layouts at once.
pub const MOST_LAYOUTS: usize = 4;

/// How long a held key waits before it repeats, in milliseconds, when
/// `region.repeat_delay` is absent (M8.64). The compositor and Settings
/// share it.
pub const REPEAT_DELAY_MS: u32 = 600;

/// How many times a second a held key repeats, when `region.repeat_rate`
/// is absent (M8.64).
pub const REPEAT_RATE: u32 = 25;

/// Whether Num Lock is on when `region.num_lock` is absent (M8.64): on,
/// except when one of the screens is a laptop's own (its connector is eDP,
/// LVDS or DSI), where it stays off. `connectors` are the screens'
/// connector names, such as `Virtual-1` or `eDP-1`.
pub fn num_lock_default(connectors: &[&str]) -> bool {
    !connectors.iter().any(|name| {
        ["eDP", "LVDS", "DSI"]
            .iter()
            .any(|own| name.starts_with(own))
    })
}

/// One layout, as xkb names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pub name: String,
    pub variant: Option<String>,
}

impl std::fmt::Display for Layout {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.variant {
            Some(variant) => write!(f, "{}({variant})", self.name),
            None => write!(f, "{}", self.name),
        }
    }
}

/// The layouts `value` names, in order, or what is wrong with its
/// spelling.
pub fn parse(value: &str) -> Result<Vec<Layout>, String> {
    let mut layouts = Vec::new();
    for part in value.split(',') {
        let part = part.trim();
        let (name, variant) = match part.split_once('(') {
            Some((name, rest)) => {
                let variant = rest.strip_suffix(')').ok_or_else(|| {
                    format!(
                        "{part:?} opens a variant it does not close; write it as \"de(nodeadkeys)\""
                    )
                })?;
                (name, Some(variant))
            }
            None => (part, None),
        };
        if !is_xkb_name(name) {
            return Err(if part.is_empty() {
                "a layout is missing; write layouts as \"us\" or \"us,ru\"".to_string()
            } else {
                format!(
                    "{name:?} is not a layout name; layouts are short names such as \"us\", \"de\" or \"ru\""
                )
            });
        }
        if let Some(variant) = variant.filter(|v| !is_xkb_variant(v)) {
            return Err(format!(
                "{variant:?} is not a variant name; variants are names such as \"nodeadkeys\""
            ));
        }
        layouts.push(Layout {
            name: name.to_string(),
            variant: variant.map(str::to_string),
        });
    }
    if layouts.len() > MOST_LAYOUTS {
        return Err(format!(
            "{} layouts given; a keyboard holds at most {MOST_LAYOUTS}",
            layouts.len()
        ));
    }
    Ok(layouts)
}

/// Lower case letters, digits, `_` and `-`, as xkb's layout names are.
fn is_xkb_name(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

/// A layout name's letters, and capitals too, which some of xkb's
/// variants have (`jp(OADG109A)`, `de(T3)`, `ua(macOS)`).
fn is_xkb_variant(s: &str) -> bool {
    is_xkb_name(&s.to_ascii_lowercase())
}

/// The layouts and the variants (`layout(variant)`) xkeyboard-config's
/// list `rules` names.
pub fn known(rules: &str) -> (BTreeSet<String>, BTreeSet<String>) {
    let (mut layouts, mut variants) = (BTreeSet::new(), BTreeSet::new());
    let mut section = "";
    for line in rules.lines() {
        if let Some(name) = line.strip_prefix("! ") {
            section = name.trim();
            continue;
        }
        let mut words = line.split_whitespace();
        let Some(name) = words.next() else {
            continue;
        };
        match section {
            "layout" => {
                layouts.insert(name.to_string());
            }
            // "  nodeadkeys      de: German (no dead keys)"
            "variant" => {
                if let Some(layout) = words.next().and_then(|w| w.strip_suffix(':')) {
                    variants.insert(format!("{layout}({name})"));
                }
            }
            _ => {}
        }
    }
    (layouts, variants)
}

/// The lines of `rules`' section named `section`, such as `layout`, with
/// the blank lines left out.
fn section_lines<'a>(rules: &'a str, section: &'a str) -> Vec<&'a str> {
    let mut current = "";
    let mut lines = Vec::new();
    for line in rules.lines() {
        if let Some(name) = line.strip_prefix("! ") {
            current = name.trim();
        } else if current == section && !line.trim().is_empty() {
            lines.push(line.trim_start());
        }
    }
    lines
}

/// The part of a list line after its first word, trimmed: the name people
/// read for the layout or variant it names.
fn after_first_word(line: &str) -> &str {
    line.split_once(char::is_whitespace)
        .map_or("", |(_, rest)| rest.trim())
}

/// Every layout xkeyboard-config's list `rules` names, with its name as
/// people read it ("German"), sorted by that name, for a list to pick
/// from.
pub fn layouts(rules: &str) -> Vec<(String, String)> {
    let mut layouts: Vec<(String, String)> = section_lines(rules, "layout")
        .into_iter()
        .filter_map(|line| {
            let name = line.split_whitespace().next()?;
            // xkb's own "A user-defined custom Layout" is no layout to pick.
            (name != "custom").then(|| (name.to_string(), after_first_word(line).to_string()))
        })
        .collect();
    layouts.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
    layouts
}

/// The name people read for `value`'s first layout, `de` or `de(nodeadkeys)`,
/// from `rules`: the layout's or the variant's description.
pub fn description(rules: &str, value: &str) -> Option<String> {
    let first = value.split(',').next()?.trim();
    match first.split_once('(') {
        Some((layout, rest)) => {
            let variant = rest.strip_suffix(')')?;
            // "  nodeadkeys      de: German (no dead keys)"
            let owner = format!("{layout}:");
            section_lines(rules, "variant")
                .into_iter()
                .find_map(|line| {
                    let mut words = line.split_whitespace();
                    let (name, owned) = (words.next()?, words.next()?);
                    if name != variant || owned != owner {
                        return None;
                    }
                    Some(
                        after_first_word(line)
                            .strip_prefix(&owner)?
                            .trim()
                            .to_string(),
                    )
                })
        }
        None => section_lines(rules, "layout").into_iter().find_map(|line| {
            let name = line.split_whitespace().next()?;
            (name == first).then(|| after_first_word(line).to_string())
        }),
    }
}

/// `value` written the one way (no spaces), checked against `rules`
/// when the machine has xkeyboard-config's list, else what is wrong.
pub fn normalize(value: &str, rules: Option<&str>) -> Result<String, String> {
    let layouts = parse(value)?;
    if let Some(rules) = rules {
        let (names, variants) = known(rules);
        for layout in &layouts {
            if !names.contains(&layout.name) {
                return Err(crate::i18n::trf(
                    "{name} is not a keyboard layout this computer knows; layouts are short names such as \"us\", \"de\", \"fr\" or \"ru\", and the Keyboard layouts row on Settings' Region page lists them all",
                    &[("name", &format!("{:?}", layout.name))],
                ));
            }
            if layout.variant.is_some() && !variants.contains(&layout.to_string()) {
                return Err(crate::i18n::trf(
                    "{layout} is not a variant of the {name} layout this computer knows; the Keyboard layouts row on Settings' Region page lists its variants",
                    &[("layout", &layout.to_string()), ("name", &layout.name)],
                ));
            }
        }
    }
    Ok(layouts
        .iter()
        .map(Layout::to_string)
        .collect::<Vec<_>>()
        .join(","))
}

/// xkb's layout and variant lists for `layouts`: `("us,de", ",nodeadkeys")`.
pub fn xkb_names(layouts: &[Layout]) -> (String, String) {
    let names: Vec<&str> = layouts.iter().map(|l| l.name.as_str()).collect();
    let variants: Vec<&str> = layouts
        .iter()
        .map(|l| l.variant.as_deref().unwrap_or(""))
        .collect();
    let variant = if variants.iter().all(|v| v.is_empty()) {
        String::new()
    } else {
        variants.join(",")
    };
    (names.join(","), variant)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn num_lock_is_on_except_on_a_laptop_screen() {
        assert!(num_lock_default(&["Virtual-1"]));
        assert!(!num_lock_default(&["eDP-1"]));
        assert!(!num_lock_default(&["HDMI-A-1", "eDP-1"]));
        assert!(!num_lock_default(&["LVDS-1"]));
        assert!(!num_lock_default(&["DSI-1"]));
        assert!(num_lock_default(&[]));
    }

    const RULES_SAMPLE: &str = "\
! model
  pc105           Generic 105-key PC

! layout
  us              English (US)
  de              German
  ru              Russian
  uz              Uzbek

! variant
  chr             us: Cherokee
  nodeadkeys      de: German (no dead keys)
  latin           uz: Uzbek (Latin)

! option
  grp             Switching to another layout
";

    #[test]
    fn reads_one_layout_several_and_variants() {
        assert_eq!(normalize("de", None).unwrap(), "de");
        assert_eq!(normalize(" us , ru ", None).unwrap(), "us,ru");
        assert_eq!(normalize("jp(OADG109A)", None).unwrap(), "jp(OADG109A)");
        assert!(parse("DE").is_err(), "layout names stay lower case");
        let layouts = parse("de(nodeadkeys),us").unwrap();
        assert_eq!(layouts[0].variant.as_deref(), Some("nodeadkeys"));
        assert_eq!(
            xkb_names(&layouts),
            ("de,us".to_string(), "nodeadkeys,".to_string())
        );
        assert_eq!(
            xkb_names(&parse("us,ru").unwrap()),
            ("us,ru".into(), String::new())
        );
    }

    #[test]
    fn refuses_what_xkb_could_not_read_and_says_how_to_write_it() {
        assert!(parse("").unwrap_err().contains("missing"));
        assert!(parse("us,,ru").unwrap_err().contains("missing"));
        assert!(parse("German").unwrap_err().contains("not a layout name"));
        assert!(
            parse("de(nodeadkeys")
                .unwrap_err()
                .contains("does not close")
        );
        assert!(parse("us,de,fr,ru,ua").unwrap_err().contains("at most 4"));
    }

    #[test]
    fn lists_the_layouts_by_the_names_people_read() {
        let listed = layouts(RULES_SAMPLE);
        let listed: Vec<(&str, &str)> = listed
            .iter()
            .map(|(name, text)| (name.as_str(), text.as_str()))
            .collect();
        assert_eq!(
            listed,
            [
                ("us", "English (US)"),
                ("de", "German"),
                ("ru", "Russian"),
                ("uz", "Uzbek"),
            ]
        );
    }

    #[test]
    fn describes_a_layout_or_a_variant_as_people_read_it() {
        assert_eq!(description(RULES_SAMPLE, "de").as_deref(), Some("German"));
        assert_eq!(
            description(RULES_SAMPLE, "uz(latin)").as_deref(),
            Some("Uzbek (Latin)")
        );
        assert_eq!(
            description(RULES_SAMPLE, "de(nodeadkeys)").as_deref(),
            Some("German (no dead keys)")
        );
        assert_eq!(
            description(RULES_SAMPLE, "ru,us").as_deref(),
            Some("Russian")
        );
        assert_eq!(description(RULES_SAMPLE, "xx"), None);
        assert_eq!(description(RULES_SAMPLE, "de(xx)"), None);
    }

    #[test]
    fn checks_names_against_xkeyboard_configs_list() {
        let (layouts, variants) = known(RULES_SAMPLE);
        assert!(layouts.contains("de") && !layouts.contains("pc105"));
        assert!(variants.contains("de(nodeadkeys)") && !variants.contains("grp"));
        assert_eq!(
            normalize("de(nodeadkeys),us", Some(RULES_SAMPLE)).unwrap(),
            "de(nodeadkeys),us"
        );
        let err = normalize("xx", Some(RULES_SAMPLE)).unwrap_err();
        assert!(err.contains("\"xx\" is not a keyboard layout"), "{err}");
        let err = normalize("us(nodeadkeys)", Some(RULES_SAMPLE)).unwrap_err();
        assert!(err.contains("not a variant of the us layout"), "{err}");
    }
}
