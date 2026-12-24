//! Sums and units typed in the app menu's search (M8.110b).
//!
//! `sum` reads a line such as `2 + 3 * 4`, `20% of 50` or `5 miles in km` and
//! gives the answer as text. It returns `None` for anything that is not a sum:
//! a lone number, plain words, an unfinished line, a date or a phone number.
//! The reader is a small recursive descent over the characters. It has no
//! dependencies, no regex and no panics.

/// A sum typed in the search, and its answer.
#[derive(Debug, Clone, PartialEq)]
pub struct Sum {
    /// What was asked, tidied, such as `5 mi`.
    pub asked: String,
    /// The answer as shown and copied, such as `8.05 km`.
    pub answer: String,
}

/// The longest text that is read, in bytes.
const MAX_BYTES: usize = 200;
/// The deepest nesting of parentheses that is read.
const MAX_NEST: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Length,
    Mass,
    Temperature,
    Volume,
    Area,
    Speed,
    Time,
    Data,
}

/// A unit: its kind, its symbol, its size in the kind's base unit and its
/// English names. Temperatures are converted by `to_kelvin` and `from_kelvin`,
/// so their factor is not used.
type Row = (Kind, &'static str, f64, &'static [&'static str]);

const UNITS: &[Row] = &[
    (Kind::Length, "mm", 0.001, &[]),
    (Kind::Length, "cm", 0.01, &[]),
    (
        Kind::Length,
        "m",
        1.0,
        &["metre", "metres", "meter", "meters"],
    ),
    (
        Kind::Length,
        "km",
        1000.0,
        &["kilometre", "kilometres", "kilometer", "kilometers"],
    ),
    (Kind::Length, "in", 0.0254, &["inch", "inches"]),
    (Kind::Length, "ft", 0.3048, &["foot", "feet"]),
    (Kind::Length, "yd", 0.9144, &["yard", "yards"]),
    (Kind::Length, "mi", 1609.344, &["mile", "miles"]),
    (Kind::Length, "nmi", 1852.0, &[]),
    (Kind::Mass, "mg", 0.001, &[]),
    (Kind::Mass, "g", 1.0, &["gram", "grams"]),
    (Kind::Mass, "kg", 1000.0, &["kilogram", "kilograms"]),
    (Kind::Mass, "t", 1_000_000.0, &["tonne", "tonnes"]),
    (Kind::Mass, "oz", 28.349_523_125, &["ounce", "ounces"]),
    (Kind::Mass, "lb", 453.592_37, &["lbs", "pound", "pounds"]),
    (Kind::Mass, "st", 6_350.293_18, &["stone", "stones"]),
    (Kind::Temperature, "°C", 1.0, &["C", "celsius"]),
    (Kind::Temperature, "°F", 1.0, &["F", "fahrenheit"]),
    (Kind::Temperature, "K", 1.0, &["kelvin"]),
    (Kind::Volume, "ml", 1.0, &[]),
    (
        Kind::Volume,
        "l",
        1000.0,
        &["litre", "litres", "liter", "liters"],
    ),
    (Kind::Volume, "cup", 236.588_236_5, &["cups"]),
    (
        Kind::Volume,
        "tbsp",
        14.786_764_781_25,
        &["tablespoon", "tablespoons"],
    ),
    (
        Kind::Volume,
        "tsp",
        4.928_921_593_75,
        &["teaspoon", "teaspoons"],
    ),
    (Kind::Volume, "pt", 473.176_473, &["pint", "pints"]),
    (Kind::Volume, "gal", 3_785.411_784, &["gallon", "gallons"]),
    (Kind::Volume, "floz", 29.573_529_562_5, &[]),
    (Kind::Area, "m2", 1.0, &[]),
    (Kind::Area, "km2", 1_000_000.0, &[]),
    (Kind::Area, "ha", 10_000.0, &["hectare", "hectares"]),
    (Kind::Area, "acre", 4_046.856_422_4, &["acres"]),
    (Kind::Area, "ft2", 0.092_903_04, &[]),
    (Kind::Speed, "m/s", 1.0, &[]),
    (Kind::Speed, "km/h", 1000.0 / 3600.0, &["kmh", "kph"]),
    (Kind::Speed, "mph", 0.44704, &[]),
    (Kind::Speed, "kn", 0.514_444, &["knot", "knots"]),
    (Kind::Time, "s", 1.0, &["second", "seconds"]),
    (Kind::Time, "min", 60.0, &["minute", "minutes"]),
    (Kind::Time, "h", 3600.0, &["hour", "hours"]),
    (Kind::Time, "d", 86_400.0, &["day", "days"]),
    (Kind::Time, "wk", 604_800.0, &["week", "weeks"]),
    (Kind::Time, "yr", 31_557_600.0, &["year", "years"]),
    (Kind::Data, "B", 1.0, &["byte", "bytes"]),
    (Kind::Data, "kB", 1000.0, &[]),
    (Kind::Data, "MB", 1_000_000.0, &[]),
    (Kind::Data, "GB", 1_000_000_000.0, &[]),
    (Kind::Data, "TB", 1_000_000_000_000.0, &[]),
    (Kind::Data, "KiB", 1024.0, &[]),
    (Kind::Data, "MiB", 1_048_576.0, &[]),
    (Kind::Data, "GiB", 1_073_741_824.0, &[]),
    (Kind::Data, "TiB", 1_099_511_627_776.0, &[]),
    (Kind::Data, "bit", 0.125, &["bits"]),
    (Kind::Data, "kbit", 125.0, &["kb"]),
    (Kind::Data, "Mbit", 125_000.0, &["Mb"]),
    (Kind::Data, "Gbit", 125_000_000.0, &["Gb"]),
];

/// The sum or unit conversion typed in the search, with its answer, or `None`
/// when the text is not one.
pub fn sum(typed: &str) -> Option<Sum> {
    if typed.len() > MAX_BYTES {
        return None;
    }
    let trimmed = typed.trim();
    let body = trimmed.strip_suffix('=').unwrap_or(trimmed).trim_end();
    if body.is_empty() || looks_like_date_or_phone(body) {
        return None;
    }
    let chars: Vec<char> = body.chars().collect();
    let toks = lex(&chars)?;
    conversion(&chars, &toks).or_else(|| plain(&chars, &toks))
}

/// Digits and dashes only, such as a date or a phone number, are not a sum.
/// A single dash between groups of 3 or more digits is a phone number, so
/// `12-5` is a sum.
fn looks_like_date_or_phone(body: &str) -> bool {
    if !body.chars().all(|c| c.is_ascii_digit() || c == '-') {
        return false;
    }
    match body.split_once('-') {
        None => false,
        Some((left, right)) => {
            body.matches('-').count() >= 2 || (left.len() >= 3 && right.len() >= 3)
        }
    }
}

/// A unit by symbol first (exact, then ignoring case), so `MB` and `Mb` differ.
fn unit_named(word: &str) -> Option<&'static Row> {
    UNITS
        .iter()
        .find(|row| row.1 == word || row.3.contains(&word))
        .or_else(|| {
            UNITS.iter().find(|row| {
                row.1.eq_ignore_ascii_case(word)
                    || row.3.iter().any(|name| name.eq_ignore_ascii_case(word))
            })
        })
}

/// A token, and the position of its first character.
type Token = (Tok, usize);

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(f64),
    Word(String),
    /// An operator or bracket. `x` stands for `×` and `x`, `/` for `÷`, `-` for `−`.
    Sym(char),
}

fn take_digits(chars: &[char], at: &mut usize) -> String {
    let mut out = String::new();
    while let Some(c) = chars.get(*at).filter(|c| c.is_ascii_digit()) {
        out.push(*c);
        *at += 1;
    }
    out
}

fn digit_run(chars: &[char], from: usize) -> usize {
    chars
        .iter()
        .skip(from)
        .take_while(|c| c.is_ascii_digit())
        .count()
}

/// Reads a number from `chars[start..]`. A ',' followed by exactly three digits
/// is a thousands separator; any other ',' followed by digits is a decimal comma.
fn number(chars: &[char], start: usize) -> Option<(f64, usize)> {
    let mut i = start;
    let mut whole = take_digits(chars, &mut i);
    while chars.get(i) == Some(&',') && digit_run(chars, i + 1) == 3 {
        i += 1;
        whole += &take_digits(chars, &mut i);
    }
    let fraction = match chars.get(i) {
        Some(&'.') => {
            i += 1;
            take_digits(chars, &mut i)
        }
        Some(&',') if digit_run(chars, i + 1) > 0 => {
            i += 1;
            take_digits(chars, &mut i)
        }
        _ => String::new(),
    };
    let whole = if whole.is_empty() {
        "0".to_string()
    } else {
        whole
    };
    let fraction = if fraction.is_empty() {
        "0".to_string()
    } else {
        fraction
    };
    let value: f64 = format!("{whole}.{fraction}").parse().ok()?;
    Some((value, i))
}

fn lex(chars: &[char]) -> Option<Vec<Token>> {
    let mut toks = Vec::new();
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        let start = i;
        let tok = if c.is_ascii_digit() || (c == '.' && digit_run(chars, i + 1) > 0) {
            let (value, next) = number(chars, i)?;
            i = next;
            Tok::Num(value)
        } else if c.is_alphabetic() || c == '°' {
            let mut word = String::new();
            while let Some(&d) = chars.get(i) {
                // A '/' inside a unit, as in `km/h`, is part of the word.
                let slash = d == '/' && chars.get(i + 1).is_some_and(|n| n.is_alphabetic());
                // A lone `x` ends at a digit, so `3x4` reads as 3 × 4.
                let digit = d.is_ascii_digit() && !word.eq_ignore_ascii_case("x");
                if !(d.is_alphabetic() || d == '°' || digit || slash) {
                    break;
                }
                word.push(d);
                i += 1;
            }
            if word.eq_ignore_ascii_case("x") {
                Tok::Sym('x')
            } else {
                Tok::Word(word)
            }
        } else {
            i += 1;
            Tok::Sym(match c {
                '×' => 'x',
                '÷' => '/',
                '\u{2212}' => '-',
                '+' | '-' | '*' | '/' | '^' | '%' | '(' | ')' => c,
                _ => return None,
            })
        };
        toks.push((tok, start));
    }
    Some(toks)
}

/// Reads all of `toks` as one expression. Gives its value and how many operators it used.
fn evaluate(toks: &[Token]) -> Option<(f64, usize)> {
    let mut parser = Parser {
        toks,
        at: 0,
        nest: 0,
        ops: 0,
    };
    let value = parser.expr()?;
    (parser.at == toks.len() && value.is_finite()).then_some((value, parser.ops))
}

/// Precedence from loosest to tightest: `+ -`, `* / x of`, unary sign, `^`
/// (right associative), then numbers, brackets, `pi`, `sqrt` and `%`.
struct Parser<'a> {
    toks: &'a [Token],
    at: usize,
    nest: usize,
    /// Binary operators and `sqrt` read so far. A line with none is not a sum.
    ops: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.at).map(|(tok, _)| tok)
    }

    fn peek_is(&self, sym: char) -> bool {
        self.peek() == Some(&Tok::Sym(sym))
    }

    fn expr(&mut self) -> Option<f64> {
        let mut value = self.term()?;
        loop {
            let minus = if self.peek_is('+') {
                false
            } else if self.peek_is('-') {
                true
            } else {
                return Some(value);
            };
            self.at += 1;
            let start = self.at;
            let rhs = self.term()?;
            // In `50 + 10%` the percentage is of the first number.
            let bare_percent = self.at == start + 2
                && matches!(self.toks.get(start), Some((Tok::Num(_), _)))
                && matches!(self.toks.get(start + 1), Some((Tok::Sym('%'), _)));
            let rhs = if bare_percent { value * rhs } else { rhs };
            self.ops += 1;
            value = if minus { value - rhs } else { value + rhs };
        }
    }

    fn term(&mut self) -> Option<f64> {
        let mut value = self.unary()?;
        loop {
            let op = match self.peek() {
                Some(Tok::Sym(c @ ('*' | '/' | 'x'))) => *c,
                Some(Tok::Word(w)) if w.eq_ignore_ascii_case("of") && self.after_percent() => '*',
                _ => return Some(value),
            };
            if op == 'x' && !self.cross_between_numbers() {
                return None;
            }
            self.at += 1;
            let rhs = self.unary()?;
            self.ops += 1;
            value = if op == '/' {
                if rhs == 0.0 {
                    return None;
                }
                value / rhs
            } else {
                value * rhs
            };
        }
    }

    fn after_percent(&self) -> bool {
        self.at > 0 && matches!(self.toks.get(self.at - 1), Some((Tok::Sym('%'), _)))
    }

    /// `x` and `×` multiply only numbers and brackets: `2 x (3)` is a sum, `pi x 2` is not.
    fn cross_between_numbers(&self) -> bool {
        let before = self.at.checked_sub(1).and_then(|i| self.toks.get(i));
        let after = self.toks.get(self.at + 1);
        matches!(before, Some((Tok::Num(_) | Tok::Sym(')'), _)))
            && matches!(after, Some((Tok::Num(_) | Tok::Sym('('), _)))
    }

    fn unary(&mut self) -> Option<f64> {
        if self.peek_is('-') {
            self.at += 1;
            return self.unary().map(|v| -v);
        }
        if self.peek_is('+') {
            self.at += 1;
            return self.unary();
        }
        self.power()
    }

    fn power(&mut self) -> Option<f64> {
        let base = self.primary()?;
        if !self.peek_is('^') {
            return Some(base);
        }
        self.at += 1;
        let exponent = self.unary()?;
        self.ops += 1;
        Some(base.powf(exponent))
    }

    fn primary(&mut self) -> Option<f64> {
        let tok = self.toks.get(self.at)?.0.clone();
        self.at += 1;
        let value = match tok {
            Tok::Num(value) => value,
            Tok::Word(word) => self.word(&word)?,
            Tok::Sym('(') => {
                self.nest += 1;
                if self.nest > MAX_NEST {
                    return None;
                }
                let inner = self.expr()?;
                self.nest -= 1;
                if !self.peek_is(')') {
                    return None;
                }
                self.at += 1;
                inner
            }
            Tok::Sym(_) => return None,
        };
        if self.peek_is('%') {
            self.at += 1;
            return Some(value / 100.0);
        }
        Some(value)
    }

    fn word(&mut self, word: &str) -> Option<f64> {
        if word.eq_ignore_ascii_case("pi") {
            return Some(std::f64::consts::PI);
        }
        if word.eq_ignore_ascii_case("sqrt") {
            let operand = self.primary()?;
            self.ops += 1;
            return Some(operand.sqrt());
        }
        None
    }
}

/// A plain sum such as `2 + 3 * 4`, answered with 10 significant digits.
fn plain(chars: &[char], toks: &[Token]) -> Option<Sum> {
    let (value, ops) = evaluate(toks)?;
    if ops == 0 {
        return None;
    }
    Some(Sum {
        asked: tidy(chars),
        answer: shown(value),
    })
}

/// A unit conversion such as `5 mi in km`: an expression, a unit, `in` or `to`, a unit.
fn conversion(chars: &[char], toks: &[Token]) -> Option<Sum> {
    let [
        expr @ ..,
        (Tok::Word(from), from_at),
        (Tok::Word(keyword), _),
        (Tok::Word(to), _),
    ] = toks
    else {
        return None;
    };
    if !keyword.eq_ignore_ascii_case("in") && !keyword.eq_ignore_ascii_case("to") {
        return None;
    }
    let (from_kind, from_sym, from_factor, _) = *unit_named(from)?;
    let (to_kind, to_sym, to_factor, _) = *unit_named(to)?;
    if from_kind != to_kind || from_sym == to_sym {
        return None;
    }
    let (value, _) = evaluate(expr)?;
    let result = if from_kind == Kind::Temperature {
        from_kelvin(to_kelvin(value, from_sym), to_sym)
    } else {
        value * from_factor / to_factor
    };
    if !result.is_finite() {
        return None;
    }
    let asked = tidy(chars.get(..*from_at).unwrap_or_default());
    Some(Sum {
        asked: format!("{asked} {from_sym}"),
        answer: format!("{} {to_sym}", converted(result)),
    })
}

fn to_kelvin(value: f64, symbol: &str) -> f64 {
    match symbol {
        "°C" => value + 273.15,
        "°F" => (value - 32.0) * 5.0 / 9.0 + 273.15,
        _ => value,
    }
}

fn from_kelvin(kelvin: f64, symbol: &str) -> f64 {
    match symbol {
        "°C" => kelvin - 273.15,
        "°F" => (kelvin - 273.15) * 9.0 / 5.0 + 32.0,
        _ => kelvin,
    }
}

/// The characters with runs of spaces collapsed to one space and the ends trimmed.
fn tidy(chars: &[char]) -> String {
    chars
        .iter()
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<&str>>()
        .join(" ")
}

/// A plain answer: 10 significant digits, zeros cut.
fn shown(value: f64) -> String {
    render(value, 10)
}

/// A converted answer: 2 decimals from 1 up, else 4 significant digits, zeros cut.
fn converted(value: f64) -> String {
    let size = value.abs();
    if (1.0..1e15).contains(&size) {
        let text = format!("{value:.2}");
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        render(value, 4)
    }
}

/// Rounds to `digits` significant digits and writes the number out, in
/// scientific form from 1e15 up and under 1e-9.
fn render(value: f64, digits: usize) -> String {
    let text = format!("{:.*e}", digits - 1, value);
    let (mantissa, exponent) = text.split_once('e').unwrap_or((text.as_str(), "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let all: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let sign = if mantissa.starts_with('-') && all.bytes().any(|b| b != b'0') {
        "-"
    } else {
        ""
    };
    let body = if (-9..15).contains(&exponent) {
        positional(&all, exponent)
    } else {
        scientific(&all, exponent)
    };
    format!("{sign}{body}")
}

/// Digits `all` with the decimal point after `exponent + 1` of them.
fn positional(all: &str, exponent: i32) -> String {
    let (whole, fraction) = if exponent >= 0 {
        let count = exponent as usize + 1;
        let whole: String = all
            .chars()
            .chain(std::iter::repeat('0'))
            .take(count)
            .collect();
        (whole, all.chars().skip(count).collect::<String>())
    } else {
        let zeros = "0".repeat(exponent.unsigned_abs() as usize - 1);
        ("0".to_string(), format!("{zeros}{all}"))
    };
    let fraction = fraction.trim_end_matches('0');
    if fraction.is_empty() {
        whole
    } else {
        format!("{whole}.{fraction}")
    }
}

/// `1.5e18` style: one digit before the point, zeros cut.
fn scientific(all: &str, exponent: i32) -> String {
    let mut chars = all.chars();
    let lead = chars.next().unwrap_or('0');
    let rest = chars.as_str().trim_end_matches('0');
    if rest.is_empty() {
        format!("{lead}e{exponent}")
    } else {
        format!("{lead}.{rest}e{exponent}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(text: &str) -> String {
        sum(text).expect("a sum").answer
    }

    fn none(text: &str) {
        assert_eq!(sum(text), None, "{text:?}");
    }

    #[test]
    fn lone_number_is_none() {
        none("2026");
        none("-5");
        none("(3)");
        none("+5");
        none("2.5");
    }

    #[test]
    fn plain_words_are_none() {
        none("hello");
        none("pi");
        none("é+1");
    }

    #[test]
    fn incomplete_sum_is_none() {
        none("5 +");
        none("2*(");
        none("5 x");
    }

    #[test]
    fn date_is_none() {
        none("2026-12-24");
    }

    #[test]
    fn phone_number_is_none() {
        none("555-1234");
    }

    #[test]
    fn short_dash_sum_is_a_sum() {
        assert_eq!(answer("12-5"), "7");
    }

    #[test]
    fn division_by_zero_is_none() {
        none("1/0");
        none("(1/0)^0");
    }

    #[test]
    fn text_over_200_bytes_is_none() {
        none(&("1+".repeat(100) + "1"));
    }

    #[test]
    fn text_of_200_bytes_or_less_is_read() {
        assert_eq!(answer(&("1+".repeat(99) + "1")), "100");
    }

    #[test]
    fn nesting_of_32_is_read() {
        let text = "(".repeat(32) + "1" + &")".repeat(32) + "+1";
        assert_eq!(answer(&text), "2");
    }

    #[test]
    fn nesting_over_32_is_none() {
        let text = "(".repeat(33) + "1" + &")".repeat(33) + "+1";
        none(&text);
    }

    #[test]
    fn times_binds_tighter_than_plus() {
        assert_eq!(answer("2+3*4"), "14");
    }

    #[test]
    fn power_is_right_associative() {
        assert_eq!(answer("2^3^2"), "512");
    }

    #[test]
    fn unary_minus_is_below_power() {
        assert_eq!(answer("-2^2"), "-4");
    }

    #[test]
    fn unary_plus_is_read() {
        assert_eq!(answer("+2*3"), "6");
    }

    #[test]
    fn decimals_with_or_without_leading_digit_are_read() {
        assert_eq!(answer("1.5*2"), "3");
        assert_eq!(answer(".5+.5"), "1");
    }

    #[test]
    fn cross_multiplies_numbers_and_brackets() {
        assert_eq!(answer("3 × 4"), "12");
        assert_eq!(answer("3x4"), "12");
        assert_eq!(answer("2 X 3"), "6");
        assert_eq!(answer("(2) x (3)"), "6");
    }

    #[test]
    fn cross_needs_numbers_or_brackets_around_it() {
        none("2 x -3");
        none("pi x 2");
    }

    #[test]
    fn division_sign_and_minus_sign_are_read() {
        assert_eq!(answer("8 ÷ 2"), "4");
        assert_eq!(answer("5 \u{2212} 2"), "3");
    }

    #[test]
    fn percent_of_a_number() {
        assert_eq!(answer("20% of 50"), "10");
        assert_eq!(answer("50 * 20%"), "10");
    }

    #[test]
    fn percent_added_or_taken_from_a_number() {
        assert_eq!(answer("50 + 10%"), "55");
        assert_eq!(answer("50 - 10%"), "45");
    }

    #[test]
    fn sqrt_with_brackets_or_a_space() {
        assert_eq!(answer("sqrt(9)"), "3");
        assert_eq!(answer("sqrt 9"), "3");
    }

    #[test]
    fn pi_is_a_constant() {
        assert_eq!(answer("pi*2"), "6.283185307");
    }

    #[test]
    fn trailing_equals_is_ignored() {
        let found = sum("2+2=").expect("a sum");
        assert_eq!(found.asked, "2+2");
        assert_eq!(found.answer, "4");
    }

    #[test]
    fn asked_collapses_inner_spaces() {
        let found = sum("  2   +  3 = ").expect("a sum");
        assert_eq!(found.asked, "2 + 3");
        assert_eq!(found.answer, "5");
    }

    #[test]
    fn comma_with_three_digits_is_a_thousands_separator() {
        assert_eq!(answer("1,000 + 1"), "1001");
    }

    #[test]
    fn other_comma_is_a_decimal_comma() {
        assert_eq!(answer("1,5 * 2"), "3");
        assert_eq!(answer("1,0005 * 2"), "2.001");
    }

    #[test]
    fn plain_answer_has_ten_significant_digits() {
        assert_eq!(answer("0.1+0.2"), "0.3");
        assert_eq!(answer("10/3"), "3.333333333");
    }

    #[test]
    fn plain_answer_is_never_negative_zero() {
        assert_eq!(answer("-0*1"), "0");
        assert_eq!(shown(-0.0), "0");
    }

    #[test]
    fn whole_answer_has_no_point() {
        assert_eq!(answer("6/2"), "3");
    }

    #[test]
    fn large_answer_is_scientific_from_1e15() {
        assert_eq!(answer("10^18*1.5"), "1.5e18");
    }

    #[test]
    fn small_answer_is_scientific_under_1e_minus_9() {
        assert_eq!(answer("1/10^10"), "1e-10");
    }

    #[test]
    fn converted_values_round_as_the_rules_say() {
        assert_eq!(converted(8.04672), "8.05");
        assert_eq!(converted(0.5), "0.5");
        assert_eq!(converted(0.0001234567), "0.0001235");
        assert_eq!(converted(-2.0), "-2");
        assert_eq!(converted(1.5e15), "1.5e15");
    }

    #[test]
    fn miles_convert_to_km_with_symbols() {
        for text in ["5 miles in km", "5mi to km"] {
            let found = sum(text).expect("a sum");
            assert_eq!(found.asked, "5 mi", "{text}");
            assert_eq!(found.answer, "8.05 km", "{text}");
        }
    }

    #[test]
    fn temperatures_convert_with_degree_signs() {
        let found = sum("72 f in c").expect("a sum");
        assert_eq!(found.asked, "72 °F");
        assert_eq!(found.answer, "22.22 °C");
        assert_eq!(answer("0 K in C"), "-273.15 °C");
    }

    #[test]
    fn conversion_takes_an_expression() {
        let found = sum("(2+3) mi in km").expect("a sum");
        assert_eq!(found.asked, "(2+3) mi");
        assert_eq!(found.answer, "8.05 km");
        assert_eq!(answer("20% of 50 mi in km"), "16.09 km");
    }

    #[test]
    fn volumes_convert_with_us_measures() {
        assert_eq!(answer("3 cups to ml"), "709.76 ml");
        assert_eq!(answer("2 liters to cups"), "8.45 cup");
    }

    #[test]
    fn inch_is_a_unit_after_a_number_and_before_in() {
        let found = sum("10 in in cm").expect("a sum");
        assert_eq!(found.asked, "10 in");
        assert_eq!(found.answer, "25.4 cm");
        assert_eq!(answer("25.4 mm in in"), "1 in");
    }

    #[test]
    fn unit_names_and_case_are_read() {
        assert_eq!(answer("5 MI in KM"), "8.05 km");
    }

    #[test]
    fn symbols_are_matched_case_sensitively_first() {
        assert_eq!(answer("1 MB in Mb"), "8 Mbit");
        assert_eq!(answer("1 Mb in kB"), "125 kB");
    }

    #[test]
    fn binary_and_decimal_data_units_convert() {
        assert_eq!(answer("1 MiB in KiB"), "1024 KiB");
        assert_eq!(answer("1 GB in MB"), "1000 MB");
    }

    #[test]
    fn mass_converts() {
        assert_eq!(answer("1 lb in g"), "453.59 g");
    }

    #[test]
    fn small_converted_value_has_four_significant_digits() {
        assert_eq!(answer("1 mm in m"), "0.001 m");
        assert_eq!(answer("1 km/h in m/s"), "0.2778 m/s");
    }

    #[test]
    fn conversion_needs_one_kind_two_units_and_a_keyword() {
        none("5 mi in kg");
        none("5 mi in miles");
        none("5 xx in km");
        none("mi in km");
        none("5 mi km");
        none("5 mi");
        none("5 in km");
    }

    #[test]
    fn odd_input_never_panics() {
        let deep = "(".repeat(10_000);
        let long = "9".repeat(300);
        for text in [
            "",
            "((((",
            "%%%",
            "é+1",
            "))))",
            "1e400",
            "x",
            "=",
            "--",
            "1,,5",
            deep.as_str(),
            long.as_str(),
        ] {
            let _ = sum(text);
        }
    }
}
