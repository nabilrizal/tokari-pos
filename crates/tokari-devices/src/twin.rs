//! One printer that Windows took for two.

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Known {
    pub name: String,
    pub driver: String,
    pub port: String,
    pub offline: bool,
}

impl Known {
    /// Only these move from one plug to another.
    fn on_usb(&self) -> bool {
        self.port.to_ascii_uppercase().contains("USB")
    }
}

/// `name` without the ` (Copy 1)` Windows adds, in whatever language.
fn base(name: &str) -> &str {
    let Some((front, last)) = name.trim_end().rsplit_once(" (") else {
        return name;
    };
    let number = last
        .strip_suffix(')')
        .and_then(|inside| inside.rsplit_once(' '))
        .is_some_and(|(word, n)| !word.is_empty() && n.parse::<u32>().is_ok());
    if number { front.trim_end() } else { name }
}

/// The printer that `chosen` has become, if it is off or gone. Nothing when it
/// could be more than one.
pub(crate) fn twin<'a>(chosen: &str, known: &'a [Known]) -> Option<&'a str> {
    let old = known.iter().find(|k| k.name == chosen);
    if old.is_some_and(|k| !k.offline || !k.on_usb()) {
        return None;
    }
    let mut found = known.iter().filter(|k| {
        k.name != chosen
            && !k.offline
            && k.on_usb()
            && base(&k.name) == base(chosen)
            && old.is_none_or(|old| old.driver == k.driver)
    });
    match (found.next(), found.next()) {
        (Some(only), None) => Some(&only.name),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn printer(name: &str, port: &str, offline: bool) -> Known {
        Known {
            name: name.into(),
            driver: "POS-58".into(),
            port: port.into(),
            offline,
        }
    }

    #[test]
    fn only_the_mark_of_a_copy_is_taken_off() {
        assert_eq!(base("POS-58 (Copy 2)"), "POS-58");
        assert_eq!(base("POS-58 (Salinan 1)"), "POS-58");
        assert_eq!(base("POS (Dapur)"), "POS (Dapur)");
        assert_eq!(base("POS (58)"), "POS (58)");
    }

    #[test]
    fn one_plugged_in_elsewhere_is_found() {
        let old = printer("POS-58", "USB001", true);
        let new = printer("POS-58 (Copy 1)", "USB002", false);
        let both = [old, new.clone()];
        assert_eq!(twin("POS-58", &both), Some("POS-58 (Copy 1)"));
        // Taken out of Windows altogether.
        assert_eq!(twin("POS-58", &[new]), Some("POS-58 (Copy 1)"));
        // And back in the first plug.
        let back = [
            printer("POS-58", "USB001", false),
            printer("POS-58 (Copy 1)", "USB002", true),
        ];
        assert_eq!(twin("POS-58 (Copy 1)", &back), Some("POS-58"));
        assert_eq!(twin("POS-58", &back), None);
    }

    #[test]
    fn another_printer_is_never_guessed_at() {
        let old = printer("POS-58", "USB001", true);
        let one = printer("POS-58 (Copy 1)", "USB002", false);
        let two = printer("POS-58 (Copy 2)", "USB003", false);
        assert_eq!(twin("POS-58", &[old.clone(), one.clone(), two]), None);
        let other = Known {
            driver: "Epson".into(),
            ..one.clone()
        };
        assert_eq!(twin("POS-58", &[old.clone(), other]), None);
        let network = printer("POS-58 (Copy 1)", "WSD-1", false);
        assert_eq!(twin("POS-58", &[old, network]), None);
        assert_eq!(twin("LAIN", &[one]), None);
    }
}
