#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Kb,
    Mb,
}

impl Unit {
    pub fn label(self) -> &'static str {
        match self {
            Self::Kb => "KB",
            Self::Mb => "MB",
        }
    }

    fn factor(self) -> usize {
        match self {
            Self::Kb => 1_000,
            Self::Mb => 1_000_000,
        }
    }

    pub fn amount(self, bytes: usize) -> String {
        let factor = self.factor();
        let whole = bytes / factor;
        let remainder = bytes % factor;
        if remainder == 0 {
            return whole.to_string();
        }
        let places = factor.ilog10() as usize;
        format!("{whole}.{remainder:0places$}")
            .trim_end_matches('0')
            .to_owned()
    }
}

pub fn parse_target(input: &str, fallback: Unit) -> Option<(usize, Unit)> {
    let input = input.trim().to_ascii_lowercase();
    let (number, unit) = if let Some(number) = input.strip_suffix("kb") {
        (number.trim_end(), Unit::Kb)
    } else if let Some(number) = input.strip_suffix("mb") {
        (number.trim_end(), Unit::Mb)
    } else {
        (input.as_str(), fallback)
    };

    let (whole, fraction) = number.split_once('.').unwrap_or((number, ""));
    if !whole
        .bytes()
        .chain(fraction.bytes())
        .all(|b| b.is_ascii_digit())
    {
        return None;
    }

    let whole_bytes = if whole.is_empty() {
        0
    } else {
        whole.parse::<usize>().ok()?.checked_mul(unit.factor())?
    };
    let mut place = unit.factor() / 10;
    let mut fractional_bytes = 0;
    for digit in fraction.bytes().take(unit.factor().ilog10() as usize) {
        fractional_bytes += usize::from(digit - b'0') * place;
        place /= 10;
    }
    let bytes = whole_bytes.checked_add(fractional_bytes)?;
    (bytes > 0).then_some((bytes, unit))
}

pub fn pretty_bytes(bytes: usize) -> String {
    let (unit, decimal_places) = match bytes {
        0..1_000 => return format!("{bytes} B"),
        1_000..1_000_000 => (Unit::Kb, 1),
        _ => (Unit::Mb, 2),
    };
    let value = bytes as f64 / unit.factor() as f64;
    let number = format!("{value:.decimal_places$}");
    format!(
        "{} {}",
        number.trim_end_matches('0').trim_end_matches('.'),
        unit.label()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_decimal_targets_and_suffixes_without_rounding_up() {
        assert!(parse_target("500", Unit::Kb) == Some((500_000, Unit::Kb)));
        assert!(parse_target(" 1.25 MB ", Unit::Kb) == Some((1_250_000, Unit::Mb)));
        assert!(parse_target(".9999kb", Unit::Mb) == Some((999, Unit::Kb)));
        assert!(parse_target("1.001 KB", Unit::Mb) == Some((1_001, Unit::Kb)));
        assert_eq!(Unit::Mb.amount(1_001), "0.001001");
        assert_eq!(Unit::Kb.amount(1_001), "1.001");
        assert_eq!(pretty_bytes(500_000), "500 KB");

        for invalid in [
            "",
            ".",
            "0",
            "-1",
            "+1",
            "1e3",
            "1.2.3",
            "0.0001",
            "9999999999999999999999999",
        ] {
            assert!(parse_target(invalid, Unit::Kb).is_none(), "{invalid}");
        }
    }
}
