//! Asks to open chats (docs/delegation-plan.md, DL4, DL7, DL13): one
//! record per question an agent sent into another sandbox's chat, in
//! `~/.cache/sbx-tools/delegations/asks/<id>.json`, so every delegation
//! server process (one per sandbox) sees them. The caller holds the
//! delegation state lock (`HostLock`) around every read-change-write.

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// At most this many hops: A asks B, B asks C; C can't ask on (DL4).
pub const MAX_DEPTH: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    /// Waiting for `answer_delegation`.
    Open,
    Answered,
    /// Timed out, or the chat ended.
    Closed,
}

impl State {
    fn word(self) -> &'static str {
        match self {
            State::Open => "open",
            State::Answered => "answered",
            State::Closed => "closed",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    /// 128 random bits as hex: one sandbox can't guess another's.
    pub id: String,
    /// The asking sandbox (`--caller`), or `sbx-tools` for a server
    /// without one.
    pub from: String,
    /// The sandbox whose chat it went to.
    pub to: String,
    /// 1 for an ask from the user's agent; one more for each hop.
    pub depth: u32,
    pub state: State,
    pub answer: Option<String>,
    /// Unix seconds after which an open ask counts as closed.
    pub deadline: u64,
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

impl Ask {
    /// Open and not past its deadline.
    pub fn waiting(&self, at: u64) -> bool {
        self.state == State::Open && at <= self.deadline
    }

    fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "from": self.from,
            "to": self.to,
            "depth": self.depth,
            "state": self.state.word(),
            "answer": self.answer,
            "deadline": self.deadline,
        })
    }

    fn from_json(v: &Value) -> Option<Ask> {
        let state = match v["state"].as_str()? {
            "open" => State::Open,
            "answered" => State::Answered,
            _ => State::Closed,
        };
        Some(Ask {
            id: v["id"].as_str()?.to_string(),
            from: v["from"].as_str()?.to_string(),
            to: v["to"].as_str()?.to_string(),
            depth: u32::try_from(v["depth"].as_u64()?).ok()?,
            state,
            answer: v["answer"].as_str().map(str::to_string),
            deadline: v["deadline"].as_u64()?,
        })
    }
}

/// A new ask id: 16 bytes from the system's random source, as hex.
pub fn new_id() -> Result<String> {
    use std::io::Read;
    let mut b = [0u8; 16];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut b))
        .context("cannot read /dev/urandom")?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.chars().all(|c| c.is_ascii_hexdigit())
}

pub fn dir(state_dir: &Path) -> Result<PathBuf> {
    let d = state_dir.join("asks");
    std::fs::create_dir_all(&d)?;
    Ok(d)
}

pub fn save(dir: &Path, ask: &Ask) -> Result<()> {
    let tmp = dir.join(format!(".{}.tmp", ask.id));
    std::fs::write(&tmp, format!("{}\n", ask.to_json()))?;
    std::fs::rename(&tmp, dir.join(format!("{}.json", ask.id)))?;
    Ok(())
}

pub fn load(dir: &Path, id: &str) -> Option<Ask> {
    if !valid_id(id) {
        return None;
    }
    let v: Value =
        serde_json::from_slice(&std::fs::read(dir.join(format!("{id}.json"))).ok()?).ok()?;
    Ask::from_json(&v).filter(|a| a.id == id)
}

/// Every record; ones that ended over a day ago are removed on the way.
pub fn all(dir: &Path) -> Vec<Ask> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let at = now();
    let mut out = Vec::new();
    for e in entries.flatten() {
        let p = e.path();
        if p.extension().is_none_or(|x| x != "json") {
            continue;
        }
        let Some(a) = std::fs::read(&p)
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            .and_then(|v| Ask::from_json(&v))
        else {
            continue;
        };
        if a.deadline + 86_400 < at {
            let _ = std::fs::remove_file(&p);
            continue;
        }
        out.push(a);
    }
    out
}

/// The depth of a new ask from `from` to `to`, or why it may not go
/// (DL4, DL13): it would be the third hop, or `to` is waiting on an ask
/// that leads back to `from`.
pub fn check(asks: &[Ask], from: &str, to: &str, at: u64) -> Result<u32> {
    let open: Vec<&Ask> = asks.iter().filter(|a| a.waiting(at)).collect();
    // What `from` was asked and hasn't answered: its own question is part
    // of answering that one.
    let answering: Vec<&&Ask> = open.iter().filter(|a| a.to == from).collect();
    let depth = 1 + answering.iter().map(|a| a.depth).max().unwrap_or(0);
    let pending = |verb: &str| -> String {
        match answering.first() {
            Some(a) => format!(
                " {verb} the question from {} with answer_delegation (id \"{}\") instead",
                a.from, a.id
            ),
            None => String::new(),
        }
    };
    if to == from {
        bail!("a chat can't ask itself");
    }
    // Who `to` is waiting on, and who they wait on, and so on.
    let mut seen = vec![to];
    let mut i = 0;
    while i < seen.len() {
        let who = seen[i];
        for a in open.iter().filter(|a| a.from == who) {
            if a.to == from {
                bail!(
                    "{to} is waiting on a question that leads back to you, so asking it would never end.{}",
                    pending("Answer")
                );
            }
            if !seen.contains(&a.to.as_str()) {
                seen.push(&a.to);
            }
        }
        i += 1;
    }
    if depth > MAX_DEPTH {
        bail!(
            "this would be a third hop (you are answering a question that was itself asked on someone's behalf), \
             and delegation stops at two.{}",
            pending("Answer")
        );
    }
    Ok(depth)
}

/// `answer_delegation` from `caller`: the ask must be addressed to it and
/// still open.
pub fn answer(dir: &Path, id: &str, caller: &str, text: &str, at: u64) -> Result<Ask> {
    let mut ask =
        load(dir, id).with_context(|| format!("there is no question with id \"{id}\""))?;
    if ask.to != caller {
        bail!("the question with id \"{id}\" was not asked to this chat");
    }
    match ask.state {
        State::Answered => bail!("the question with id \"{id}\" was answered already"),
        State::Closed => {
            bail!("the question with id \"{id}\" is closed (it timed out or its chat ended)")
        }
        State::Open if at > ask.deadline => {
            bail!(
                "the question with id \"{id}\" timed out; the asking agent no longer waits for it"
            )
        }
        State::Open => {}
    }
    ask.state = State::Answered;
    ask.answer = Some(text.to_string());
    save(dir, &ask)?;
    Ok(ask)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(id: &str, from: &str, to: &str, depth: u32) -> Ask {
        Ask {
            id: id.repeat(32 / id.len()),
            from: from.into(),
            to: to.into(),
            depth,
            state: State::Open,
            answer: None,
            deadline: 1000,
        }
    }

    #[test]
    fn depth_counts_hops_and_stops_at_two() {
        assert_eq!(check(&[], "a", "b", 10).unwrap(), 1);
        let ab = ask("1", "a", "b", 1);
        assert_eq!(check(std::slice::from_ref(&ab), "b", "c", 10).unwrap(), 2);
        let bc = ask("2", "b", "c", 2);
        let e = check(&[ab.clone(), bc.clone()], "c", "d", 10)
            .unwrap_err()
            .to_string();
        assert!(e.contains("third hop"), "{e}");
        assert!(e.contains("with answer_delegation (id \"22222222"), "{e}");
        // A closed or timed-out ask doesn't count.
        let mut closed = bc.clone();
        closed.state = State::Closed;
        assert_eq!(check(&[ab.clone(), closed], "c", "d", 10).unwrap(), 1);
        assert_eq!(check(&[ab, bc], "c", "d", 2000).unwrap(), 1);
    }

    #[test]
    fn a_cycle_is_refused() {
        // a asks b; b asks a back: refused.
        let ab = ask("1", "a", "b", 1);
        let e = check(std::slice::from_ref(&ab), "b", "a", 10)
            .unwrap_err()
            .to_string();
        assert!(e.contains("leads back to you"), "{e}");
        assert!(e.contains("question from a"), "{e}");
        // a asks b, b asks c; c asks a: refused through b.
        let bc = ask("2", "b", "c", 2);
        assert!(check(&[ab.clone(), bc.clone()], "c", "a", 10).is_err());
        // d asks a while a waits on b: fine (no path back to d).
        assert_eq!(check(&[ab, bc], "d", "a", 10).unwrap(), 1);
        assert!(check(&[], "a", "a", 10).is_err());
    }

    #[test]
    fn answers_go_to_the_right_chat_once() {
        let d = std::env::temp_dir().join(format!("sbx-asks-{}", std::process::id()));
        let d = dir(&d).unwrap();
        let id = new_id().unwrap();
        assert_eq!(id.len(), 32);
        let t = now();
        let a = Ask {
            id: id.clone(),
            deadline: t + 100,
            ..ask("1", "omp-p", "codex-p", 1)
        };
        save(&d, &a).unwrap();
        assert!(
            answer(&d, &id, "claude-p", "x", t)
                .unwrap_err()
                .to_string()
                .contains("not asked to this chat")
        );
        assert!(answer(&d, "f".repeat(32).as_str(), "codex-p", "x", t).is_err());
        assert!(answer(&d, "../x", "codex-p", "x", t).is_err());
        assert!(
            answer(&d, &id, "codex-p", "late", t + 101)
                .unwrap_err()
                .to_string()
                .contains("timed out")
        );
        let done = answer(&d, &id, "codex-p", "391", t).unwrap();
        assert_eq!(done.answer.as_deref(), Some("391"));
        assert_eq!(load(&d, &id).unwrap().state, State::Answered);
        assert!(
            answer(&d, &id, "codex-p", "again", t)
                .unwrap_err()
                .to_string()
                .contains("answered already")
        );
        assert_eq!(all(&d).len(), 1);
        let _ = std::fs::remove_dir_all(d.parent().unwrap());
    }
}
