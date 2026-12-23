//! Suggesting a likely correction when a recipient's domain looks like a misspelt common mail
//! provider (for example `gmial.com`, `gmail.co`, `gmail.con`, `hotmial.com`, `outlok.com`,
//! `yaho.com`, `iclod.com`).
//!
//! Pure function: no network, no DNS, never logs an address. False alarms are worse than misses,
//! so real domains near the common ones are never flagged.

/// Real domains that must never be flagged even when they sit within one edit of a common target.
const KNOWN_REAL_DOMAINS: &[&str] = &[
    "gmail.com",
    "googlemail.com",
    "hotmail.com",
    "hotmail.co.uk",
    "hotmail.com.tr",
    "hotmail.fr",
    "hotmail.de",
    "hotmail.es",
    "hotmail.it",
    "hotmail.ca",
    "hotmail.com.br",
    "hotmail.com.au",
    "hotmail.nl",
    "hotmail.be",
    "hotmail.se",
    "outlook.com",
    "outlook.com.tr",
    "outlook.co.uk",
    "outlook.de",
    "outlook.fr",
    "outlook.es",
    "outlook.it",
    "outlook.jp",
    "outlook.com.au",
    "outlook.com.br",
    "outlook.be",
    "outlook.nl",
    "yahoo.com",
    "yahoo.co.uk",
    "yahoo.com.tr",
    "yahoo.co.jp",
    "yahoo.fr",
    "yahoo.de",
    "yahoo.es",
    "yahoo.it",
    "yahoo.ca",
    "yahoo.com.br",
    "yahoo.com.au",
    "yahoo.in",
    "yahoo.co.in",
    "icloud.com",
    "me.com",
    "mac.com",
    "live.com",
    "live.co.uk",
    "live.com.tr",
    "live.de",
    "live.fr",
    "live.nl",
    "live.ca",
    "live.com.au",
    "msn.com",
    "mail.com",
    "email.com",
    "ymail.com",
    "rocketmail.com",
    "gmx.com",
    "gmx.net",
    "gmx.de",
    "gmx.at",
    "gmx.ch",
    "gmx.fr",
    "gmx.co.uk",
    "web.de",
    "t-online.de",
    "proton.me",
    "proton.com",
    "protonmail.com",
    "protonmail.ch",
    "pm.me",
    "fastmail.com",
    "fastmail.fm",
    "fastmail.org",
    "fastmail.net",
    "tuta.io",
    "tuta.com",
    "tutanota.com",
    "tutanota.de",
    "yandex.com",
    "yandex.ru",
    "yandex.com.tr",
    "aol.com",
    "zoho.com",
    "zohomail.com",
    "hey.com",
    "mailbox.org",
    "posteo.de",
    "posteo.net",
    "cloud.com",
    "pcloud.com",
    "ucloud.com",
    "wahoo.com",
    "photon.me",
    "gotmail.com",
    "dotmail.com",
    "notmail.com",
];

/// Common `.com` mail domains long enough that edit distance 1 on the SLD is reliably a typo.
const COM_TARGETS: &[(&str, &str)] = &[
    ("gmail", "gmail.com"),
    ("hotmail", "hotmail.com"),
    ("outlook", "outlook.com"),
    ("yahoo", "yahoo.com"),
    ("icloud", "icloud.com"),
    ("protonmail", "protonmail.com"),
    ("fastmail", "fastmail.com"),
    ("yandex", "yandex.com"),
];

/// Missing-dot spellings of unmistakable provider domains.
const MISSING_DOT_TARGETS: &[(&str, &str)] = &[
    ("gmailcom", "gmail.com"),
    ("hotmailcom", "hotmail.com"),
    ("outlookcom", "outlook.com"),
    ("yahoocom", "yahoo.com"),
    ("icloudcom", "icloud.com"),
    ("protonmailcom", "protonmail.com"),
];

/// Common misspelt `.com` endings (including `.co`, `.cm`, `.om` for unmistakable major providers).
const WRONG_COM_TLDS: &[&str] = &[
    "con", "cmo", "ocm", "comm", "cm", "om", "cpm", "vom", "xom", "cim", "clm", "comn", "coom", "coim", "cok", "copm",
    "col", "co",
];

/// Non-existent `.com` typo endings safe to flag even on short real provider SLDs (`live`, `gmx`, `aol`, `mail`).
const IMPOSSIBLE_COM_TLDS: &[&str] =
    &["con", "cmo", "ocm", "comm", "cpm", "vom", "xom", "cim", "clm", "comn", "coom", "coim", "cok", "copm"];

/// Short real `.com` provider SLDs where only impossible `.com` typo endings are flagged (never SLD edits).
const SHORT_COM_TARGETS: &[(&str, &str)] =
    &[("live", "live.com"), ("gmx", "gmx.com"), ("aol", "aol.com"), ("mail", "mail.com")];

/// Common misspelt `.me` endings for `proton.me`.
const WRONG_ME_TLDS: &[&str] = &["m", "em", "ne", "mee", "mr", "mw"];

/// Optimal String Alignment (Damerau-Levenshtein) distance between two ASCII strings, counting a
/// swap of two adjacent characters as one edit.
fn osa_distance(a: &[u8], b: &[u8]) -> usize {
    let (m, n) = (a.len(), b.len());
    if m.abs_diff(n) > 1 {
        return m.abs_diff(n);
    }
    let mut prev2 = vec![0usize; n + 1];
    let mut prev1: Vec<usize> = (0..=n).collect();
    let mut curr = vec![0usize; n + 1];
    for i in 1..=m {
        curr[0] = i;
        for j in 1..=n {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut best = (prev1[j] + 1).min(curr[j - 1] + 1).min(prev1[j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(prev2[j - 2] + 1);
            }
            curr[j] = best;
        }
        std::mem::swap(&mut prev2, &mut prev1);
        std::mem::swap(&mut prev1, &mut curr);
    }
    prev1[n]
}

/// Guards against word-family false alarms where changing only the leading letter (or dropping it)
/// yields another plausible domain (e.g. `ymail.com`, `email.com`, `fmail.com`, `pcloud.com`,
/// `gotmail.com`, `eastmail.com`, `wahoo.com`, `photon.me`).
fn plausible_other_word(sld: &str, target_sld: &str) -> bool {
    match target_sld {
        "gmail" => sld == "mail" || (sld.len() == 5 && sld.ends_with("mail")),
        "icloud" => sld == "cloud" || (sld.len() == 6 && sld.ends_with("cloud")),
        "hotmail" => sld.len() == 7 && sld.ends_with("otmail"),
        "fastmail" => sld.len() == 8 && sld.ends_with("astmail"),
        "yahoo" => sld.len() == 5 && sld.ends_with("ahoo"),
        "proton" => matches!(sld, "photon" | "croton" | "protons"),
        _ => false,
    }
}

/// Suggests the likely common mail domain for a misspelt `domain`, or `None` when the domain is
/// already valid, real, unfamiliar or ambiguous.
pub fn suggest_domain(domain: &str) -> Option<&'static str> {
    let lower = domain.trim().to_ascii_lowercase();
    if lower.is_empty() || !lower.is_ascii() || lower.bytes().any(|b| b.is_ascii_whitespace()) {
        return None;
    }
    if KNOWN_REAL_DOMAINS.contains(&lower.as_str()) {
        return None;
    }
    if let Some((_, target)) = MISSING_DOT_TARGETS.iter().find(|(bad, _)| *bad == lower) {
        return Some(target);
    }
    let (sld, tld) = lower.split_once('.')?;
    // Never flag subdomains or multi-part country TLDs (e.g. `hotmail.co.uk`, `yahoo.com.tr`).
    if sld.is_empty() || tld.is_empty() || tld.contains('.') {
        return None;
    }
    // 1. Exact provider SLD with a common wrong ending.
    for &(target_sld, target_full) in COM_TARGETS {
        if sld == target_sld && WRONG_COM_TLDS.contains(&tld) {
            return Some(target_full);
        }
    }
    for &(target_sld, target_full) in SHORT_COM_TARGETS {
        if sld == target_sld && IMPOSSIBLE_COM_TLDS.contains(&tld) {
            return Some(target_full);
        }
    }
    if sld == "proton" && WRONG_ME_TLDS.contains(&tld) {
        return Some("proton.me");
    }
    // 2. Edit distance 1 (counting adjacent transpositions as 1) on the SLD.
    let mut found: Option<&'static str> = None;
    if tld == "com" || WRONG_COM_TLDS.contains(&tld) {
        for &(target_sld, target_full) in COM_TARGETS {
            if sld == target_sld || plausible_other_word(sld, target_sld) {
                continue;
            }
            if osa_distance(sld.as_bytes(), target_sld.as_bytes()) == 1 {
                if found.is_some() {
                    return None;
                }
                found = Some(target_full);
            }
        }
    } else if (tld == "me" || WRONG_ME_TLDS.contains(&tld))
        && sld != "proton"
        && !plausible_other_word(sld, "proton")
        && osa_distance(sld.as_bytes(), b"proton") == 1
    {
        found = Some("proton.me");
    }
    found
}

/// Suggests the corrected full email address when `email`'s domain looks like a misspelt common
/// mail domain, preserving the local part verbatim. Returns `None` for invalid or real addresses.
pub fn suggest_address(email: &str) -> Option<String> {
    let trimmed = email.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_whitespace) {
        return None;
    }
    let (local, domain) = trimmed.split_once('@')?;
    if local.is_empty() || domain.contains('@') {
        return None;
    }
    let suggested = suggest_domain(domain)?;
    Some(format!("{local}@{suggested}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn common_misspellings_give_the_wanted_domain() {
        let cases = [
            // Transpositions, deletions, insertions, substitutions on SLD
            ("gmial.com", "gmail.com"),
            ("gamil.com", "gmail.com"),
            ("gmal.com", "gmail.com"),
            ("gmai.com", "gmail.com"),
            ("gmali.com", "gmail.com"),
            ("gmil.com", "gmail.com"),
            ("gnail.com", "gmail.com"),
            ("gmaill.com", "gmail.com"),
            ("ggmail.com", "gmail.com"),
            ("gmeil.com", "gmail.com"),
            ("gmsil.com", "gmail.com"),
            ("hotmial.com", "hotmail.com"),
            ("hotmal.com", "hotmail.com"),
            ("hotmai.com", "hotmail.com"),
            ("hotamil.com", "hotmail.com"),
            ("htomail.com", "hotmail.com"),
            ("hotmaill.com", "hotmail.com"),
            ("outlok.com", "outlook.com"),
            ("outllok.com", "outlook.com"),
            ("otulook.com", "outlook.com"),
            ("oultook.com", "outlook.com"),
            ("outloook.com", "outlook.com"),
            ("outloo.com", "outlook.com"),
            ("yaho.com", "yahoo.com"),
            ("yhaoo.com", "yahoo.com"),
            ("yahho.com", "yahoo.com"),
            ("yahooo.com", "yahoo.com"),
            ("yaoo.com", "yahoo.com"),
            ("iclod.com", "icloud.com"),
            ("icluod.com", "icloud.com"),
            ("icolud.com", "icloud.com"),
            ("iclou.com", "icloud.com"),
            ("icoud.com", "icloud.com"),
            ("protonmial.com", "protonmail.com"),
            ("protonmal.com", "protonmail.com"),
            ("protomail.com", "protonmail.com"),
            ("protn.me", "proton.me"),
            ("prton.me", "proton.me"),
            ("fastmial.com", "fastmail.com"),
            ("fastmal.com", "fastmail.com"),
            // Wrong endings
            ("gmail.co", "gmail.com"),
            ("gmail.con", "gmail.com"),
            ("gmail.cm", "gmail.com"),
            ("gmail.om", "gmail.com"),
            ("gmail.cmo", "gmail.com"),
            ("gmail.ocm", "gmail.com"),
            ("gmail.comm", "gmail.com"),
            ("hotmail.co", "hotmail.com"),
            ("hotmail.con", "hotmail.com"),
            ("outlook.co", "outlook.com"),
            ("outlook.con", "outlook.com"),
            ("yahoo.co", "yahoo.com"),
            ("yahoo.con", "yahoo.com"),
            ("icloud.co", "icloud.com"),
            ("icloud.con", "icloud.com"),
            ("protonmail.co", "protonmail.com"),
            ("proton.em", "proton.me"),
            ("live.con", "live.com"),
            ("gmx.con", "gmx.com"),
            // Combined SLD typo + wrong ending, and missing dot
            ("gmial.con", "gmail.com"),
            ("hotmial.co", "hotmail.com"),
            ("gmailcom", "gmail.com"),
            ("outlookcom", "outlook.com"),
        ];
        for (typed, wanted) in cases {
            assert_eq!(suggest_domain(typed), Some(wanted), "expected {typed} -> {wanted}");
            assert_eq!(
                suggest_address(&format!("Alice.Smith@{typed}")),
                Some(format!("Alice.Smith@{wanted}")),
                "address for {typed}"
            );
        }
    }

    #[test]
    fn real_domains_and_near_neighbours_are_never_flagged() {
        let real = [
            "gmail.com",
            "googlemail.com",
            "mail.com",
            "email.com",
            "ymail.com",
            "fmail.com",
            "hmail.com",
            "pmail.com",
            "zmail.com",
            "gmx.com",
            "gmx.net",
            "gmx.de",
            "gmx.at",
            "gmx.ch",
            "live.com",
            "live.co.uk",
            "live.com.tr",
            "me.com",
            "mac.com",
            "icloud.com",
            "cloud.com",
            "pcloud.com",
            "ucloud.com",
            "hotmail.com",
            "hotmail.co.uk",
            "hotmail.com.tr",
            "hotmail.fr",
            "hotmail.de",
            "yahoo.com",
            "yahoo.com.tr",
            "yahoo.co.uk",
            "yahoo.co.jp",
            "yahoo.fr",
            "outlook.com",
            "outlook.com.tr",
            "outlook.co.uk",
            "outlook.de",
            "proton.me",
            "proton.com",
            "protonmail.com",
            "protonmail.ch",
            "pm.me",
            "photon.me",
            "fastmail.com",
            "fastmail.fm",
            "eastmail.com",
            "gotmail.com",
            "dotmail.com",
            "wahoo.com",
            "aol.com",
            "love.com",
            "life.com",
            "line.com",
            "web.de",
            "posteo.de",
            "mailbox.org",
            "tuta.io",
            "tutanota.com",
            "yandex.com",
            "yandex.ru",
            "yandex.com.tr",
            "zoho.com",
            "hey.com",
            "sub.gmail.com",
            "mail.outlook.com",
            "gmail.org",
            "gmail.net",
            "company.co",
            "example.com",
            "kweb.ovh",
        ];
        for domain in real {
            assert_eq!(suggest_domain(domain), None, "must not flag real domain {domain}");
            assert_eq!(suggest_address(&format!("user@{domain}")), None, "must not flag user@{domain}");
        }
        // Invalid inputs give nothing.
        for bad in ["", "plain", "a@b@c", "a @gmial.com", "@gmial.com", "a@"] {
            assert_eq!(suggest_address(bad), None, "{bad:?}");
        }
    }
}
