//! Names of devices as the API and the page say them.

use std::collections::HashSet;

/// What udev puts before the MAC address when it names an adapter after it: Ethernet, Wi-Fi and
/// mobile broadband, mostly those on USB.
const MAC_NAMED: [&str; 3] = ["enx", "wlx", "wwx"];
const MAC_DIGITS: usize = 12;

/// The name without the MAC address in it: `enx001122334455` is `enx`. What kind of thing it is
/// stays in its `kind`.
pub fn without_mac(name: &str) -> String {
    let after = |prefix: &&str| {
        let rest = name.strip_prefix(prefix)?;
        let (mac, rest) = rest.split_at_checked(MAC_DIGITS)?;
        let is_mac = mac.bytes().all(|b| b.is_ascii_hexdigit());
        is_mac.then(|| format!("{prefix}{rest}"))
    };
    MAC_NAMED
        .iter()
        .find_map(after)
        .unwrap_or_else(|| name.to_owned())
}

/// The second of a name is `name 2`, and so on.
pub fn number_repeats<'a>(names: impl IntoIterator<Item = &'a mut String>) {
    let mut taken = HashSet::new();
    for name in names {
        let first = name.clone();
        let mut number = 1;
        while !taken.insert(name.clone()) {
            number += 1;
            *name = format!("{first} {number}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_the_mac_address_out_and_leaves_other_names() {
        for (name, wanted) in [
            ("enx001122334455", "enx"),
            ("wlx0011223344aF", "wlx"),
            ("wwx001122334455_phy", "wwx_phy"),
            ("enx00112233445", "enx00112233445"),
            ("enx00112233445g", "enx00112233445g"),
            ("enx0011223344é", "enx0011223344é"),
            ("enp1s0", "enp1s0"),
            ("eth0", "eth0"),
        ] {
            assert_eq!(without_mac(name), wanted, "{name}");
        }
    }

    #[test]
    fn numbers_the_names_that_repeat() {
        let mut names = ["a", "b", "a", "a 2", "a"].map(str::to_owned);
        number_repeats(&mut names);
        assert_eq!(names, ["a", "b", "a 2", "a 2 2", "a 3"]);
    }
}
