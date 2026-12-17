//! The hosts macOS VMs may reach through their proxy (MV16): sbx-tools'
//! defaults (macos/policy.txt and shared/policy/*.txt, embedded) changed
//! by the user's own list, `~/.config/sbx-tools/macos/policy.txt`. Its
//! lines are `HOST[:PORT]` (allowed) or `-HOST[:PORT]` (a default taken
//! out). The proxy reads it on every connection, so a change applies at
//! once, to every VM.

use anyhow::{Context, Result, bail};
use std::path::PathBuf;

/// Embedded copies (`scripts/sync-shared` keeps them in step).
const DEFAULTS: &str = include_str!("policy.txt");
const SHARED: &str = include_str!("shared-policy.txt");

/// One rule: a host name or `*.domain`, and a port.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Rule {
    pub host: String,
    pub port: u16,
}

impl std::fmt::Display for Rule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}", self.host, self.port)
    }
}

/// Parse `HOST[:PORT]` (443 by default). Host names only: letters,
/// digits, `-` and `.`, optionally after `*.`.
pub fn parse_rule(s: &str) -> Result<Rule> {
    let s = s.trim().to_ascii_lowercase();
    let (host, port) = match s.rsplit_once(':') {
        Some((h, p)) => (
            h.to_string(),
            p.parse::<u16>()
                .ok()
                .filter(|p| *p > 0)
                .with_context(|| format!("{s}: bad port"))?,
        ),
        None => (s.clone(), 443),
    };
    let name = host.strip_prefix("*.").unwrap_or(&host);
    let ok = !name.is_empty()
        && name.contains('.')
        && !name.starts_with(['.', '-'])
        && !name.ends_with(['.', '-'])
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.');
    if !ok {
        bail!(
            "{s}: expected a host name such as api.example.com or *.example.com, with an optional :PORT"
        );
    }
    Ok(Rule { host, port })
}

fn parse_list(text: &str) -> Vec<Rule> {
    text.lines()
        .map(|l| l.split('#').next().unwrap_or("").trim())
        .filter(|l| !l.is_empty())
        .filter_map(|l| parse_rule(l).ok())
        .collect()
}

/// sbx-tools' default rules.
pub fn defaults() -> Vec<Rule> {
    let mut rules = parse_list(DEFAULTS);
    rules.extend(parse_list(SHARED));
    rules.sort();
    rules.dedup();
    rules
}

pub fn user_file() -> Result<PathBuf> {
    let base = match std::env::var_os("XDG_CONFIG_HOME") {
        Some(d) if !d.is_empty() => PathBuf::from(d),
        _ => crate::stage::home()?.join(".config"),
    };
    Ok(base.join("sbx-tools").join("macos").join("policy.txt"))
}

/// The user's list: (added, taken out).
fn user() -> (Vec<Rule>, Vec<Rule>) {
    let text = user_file()
        .ok()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .unwrap_or_default();
    let (mut added, mut removed) = (Vec::new(), Vec::new());
    for line in text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        match line.strip_prefix('-') {
            Some(r) => removed.extend(parse_rule(r).ok()),
            None => added.extend(parse_rule(line).ok()),
        }
    }
    (added, removed)
}

/// The rules in force.
pub fn load() -> Vec<Rule> {
    let (added, removed) = user();
    let mut rules: Vec<Rule> = defaults()
        .into_iter()
        .filter(|r| !removed.contains(r))
        .chain(added)
        .collect();
    rules.sort();
    rules.dedup();
    rules
}

/// Whether `rules` let a VM reach `host:port`. `*.d` matches every name
/// under `d`, not `d` itself.
pub fn allows(rules: &[Rule], host: &str, port: u16) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    rules.iter().any(|r| {
        r.port == port
            && match r.host.strip_prefix("*.") {
                Some(d) => {
                    host.len() > d.len() + 1
                        && host.ends_with(d)
                        && host[..host.len() - d.len()].ends_with('.')
                }
                None => r.host == host,
            }
    })
}

fn write_user(added: &[Rule], removed: &[Rule]) -> Result<()> {
    let path = user_file()?;
    let dir = path.parent().context("no folder")?;
    std::fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    let mut text = String::from(
        "# sbx-tools macOS VM network policy: HOST[:PORT] allows, -HOST[:PORT] takes a default out.\n\
         # Change it with: sbx-tools macos policy allow|rm HOST\n",
    );
    for r in added {
        text.push_str(&format!("{r}\n"));
    }
    for r in removed {
        text.push_str(&format!("-{r}\n"));
    }
    crate::stage::replace_file(dir, "policy.txt", text.as_bytes(), 0o600)
}

/// `sbx-tools macos policy ls`.
pub fn ls() -> Result<()> {
    let defaults = defaults();
    let (added, removed) = user();
    for r in load() {
        let from = if defaults.contains(&r) {
            "default"
        } else {
            "added"
        };
        println!("{r}  {from}");
    }
    for r in removed.iter().filter(|r| defaults.contains(r)) {
        println!("{r}  removed (a default)");
    }
    let _ = added;
    Ok(())
}

/// `sbx-tools macos policy allow HOST[:PORT]...`.
pub fn allow(hosts: &[String]) -> Result<()> {
    let (mut added, mut removed) = user();
    let defaults = defaults();
    for h in hosts {
        let r = parse_rule(h)?;
        removed.retain(|x| *x != r);
        if !defaults.contains(&r) && !added.contains(&r) {
            added.push(r.clone());
        }
        crate::log(&format!("allowed {r} for every macOS VM"));
    }
    write_user(&added, &removed)
}

/// `sbx-tools macos policy rm HOST[:PORT]...`.
pub fn rm(hosts: &[String]) -> Result<()> {
    let (mut added, mut removed) = user();
    let defaults = defaults();
    for h in hosts {
        let r = parse_rule(h)?;
        if added.contains(&r) {
            added.retain(|x| *x != r);
        } else if defaults.contains(&r) {
            if !removed.contains(&r) {
                removed.push(r.clone());
            }
        } else {
            bail!("{r} is not in the policy (sbx-tools macos policy ls lists it)");
        }
        crate::log(&format!("removed {r}"));
    }
    write_user(&added, &removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_parse_and_match() {
        let rules = vec![
            parse_rule("*.apple.com").unwrap(),
            parse_rule("github.com:443").unwrap(),
            parse_rule("ocsp.example.org:80").unwrap(),
        ];
        assert!(allows(&rules, "api.appstoreconnect.apple.com", 443));
        assert!(allows(&rules, "API.Apple.com.", 443));
        assert!(!allows(&rules, "apple.com", 443));
        assert!(!allows(&rules, "evilapple.com", 443));
        assert!(!allows(&rules, "x.apple.com", 80));
        assert!(allows(&rules, "github.com", 443));
        assert!(!allows(&rules, "api.github.com", 443));
        assert!(allows(&rules, "ocsp.example.org", 80));
        assert!(parse_rule("http://x.com").is_err());
        assert!(parse_rule("localhost").is_err());
        assert!(parse_rule("a.com:0").is_err());
        assert!(parse_rule("10.0.0.1").is_ok());
    }

    #[test]
    fn defaults_cover_apple_mise_and_the_model_providers() {
        let d = defaults();
        for (h, p) in [
            ("api.appstoreconnect.apple.com", 443),
            ("ocsp2.apple.com", 80),
            ("mise.jdx.dev", 443),
            ("release-assets.githubusercontent.com", 443),
            ("api.anthropic.com", 443),
            ("api.openai.com", 443),
        ] {
            assert!(allows(&d, h, p), "{h}:{p}");
        }
        assert!(!allows(&d, "example.com", 443));
    }
}
