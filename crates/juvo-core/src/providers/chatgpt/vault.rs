//! Long secrets in the keychain. Windows Credential Manager holds at most
//! 2560 bytes per entry, so longer ones are split over several.

use crate::platform::{PlatformResult, Secret, SecretStore};

/// Windows stores two bytes per character.
const PART: usize = if cfg!(target_os = "windows") {
    1200
} else {
    1 << 20
};

fn part_name(name: &str, i: usize) -> String {
    if i == 0 {
        name.to_owned()
    } else {
        format!("{name}.{i}")
    }
}

pub(super) fn save(store: &dyn SecretStore, name: &str, value: &Secret) -> PlatformResult<()> {
    save_in(store, name, value, PART)
}

/// `value` must be ASCII. The first part starts with the number of parts.
fn save_in(store: &dyn SecretStore, name: &str, value: &Secret, part: usize) -> PlatformResult<()> {
    let before = count(store, name)?;
    let parts: Vec<&str> = split(value.expose(), part);
    for (i, p) in parts.iter().enumerate().skip(1) {
        store.set_secret(&part_name(name, i), &Secret::new(*p))?;
    }
    // Written last: until then the old first part is still there.
    let first = format!("{}\n{}", parts.len(), parts[0]);
    store.set_secret(name, &Secret::new(first))?;
    for i in parts.len()..before {
        store.delete_secret(&part_name(name, i))?;
    }
    Ok(())
}

fn split(text: &str, part: usize) -> Vec<&str> {
    if text.len() <= part || !text.is_ascii() {
        return vec![text];
    }
    (0..text.len())
        .step_by(part)
        .map(|i| &text[i..(i + part).min(text.len())])
        .collect()
}

fn count(store: &dyn SecretStore, name: &str) -> PlatformResult<usize> {
    Ok(store
        .get_secret(name)?
        .and_then(|s| s.expose().split_once('\n')?.0.parse().ok())
        .unwrap_or(0))
}

/// `None` when there is nothing, or nothing complete.
pub(super) fn load(store: &dyn SecretStore, name: &str) -> PlatformResult<Option<Secret>> {
    let Some(first) = store.get_secret(name)? else {
        return Ok(None);
    };
    let Some((n, start)) = first.expose().split_once('\n') else {
        return Ok(None);
    };
    let mut text = start.to_owned();
    for i in 1..n.parse().unwrap_or(0) {
        match store.get_secret(&part_name(name, i))? {
            Some(p) => text.push_str(p.expose()),
            None => return Ok(None),
        }
    }
    Ok(Some(Secret::new(text)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::fake::FakePlatform;

    #[test]
    fn long_values_survive_and_leave_nothing_behind() {
        let p = FakePlatform::new();
        for text in [
            "x".repeat(25),
            "short".into(),
            "y".repeat(40),
            String::new(),
        ] {
            save_in(&p, "a", &Secret::new(text.clone()), 10).unwrap();
            assert_eq!(load(&p, "a").unwrap().unwrap().expose(), text);
        }
        assert_eq!(p.get_secret("a.1").unwrap(), None, "old parts are removed");
    }

    #[test]
    fn parts_fit_into_windows_entries() {
        let p = FakePlatform::new();
        save_in(&p, "a", &Secret::new("x".repeat(5_000)), 1200).unwrap();
        for i in 0..5 {
            let part = p.get_secret(&part_name("a", i)).unwrap().unwrap();
            assert!(part.expose().len() * 2 <= 2560);
        }
    }

    #[test]
    fn a_missing_part_means_no_value() {
        let p = FakePlatform::new();
        assert_eq!(load(&p, "a").unwrap(), None);
        save_in(&p, "a", &Secret::new("x".repeat(25)), 10).unwrap();
        p.delete_secret("a.1").unwrap();
        assert_eq!(load(&p, "a").unwrap(), None);
    }
}
