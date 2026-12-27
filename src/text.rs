//! Pure string helpers, no Windows calls except `exists` passed in.

/// Split a startup command into program and arguments. Unquoted paths with
/// spaces are resolved the way Windows does: the shortest prefix that exists.
pub fn split_command(cmd: &str, exists: impl Fn(&str) -> bool) -> (String, String) {
    let cmd = cmd.trim();
    if let Some(rest) = cmd.strip_prefix('"') {
        return match rest.find('"') {
            Some(i) => (rest[..i].to_string(), rest[i + 1..].trim().to_string()),
            None => (rest.to_string(), String::new()),
        };
    }
    let ends = cmd.match_indices(' ').map(|(i, _)| i).chain([cmd.len()]);
    for i in ends {
        let p = &cmd[..i];
        if exists(p) {
            return (p.to_string(), cmd[i..].trim().to_string());
        }
        if exists(&format!("{p}.exe")) {
            return (format!("{p}.exe"), cmd[i..].trim().to_string());
        }
    }
    match cmd.split_once(' ') {
        Some((a, b)) => (a.to_string(), b.trim().to_string()),
        None => (cmd.to_string(), String::new()),
    }
}

pub fn expand_env(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(a) = rest.find('%') {
        out.push_str(&rest[..a]);
        let tail = &rest[a + 1..];
        match tail.find('%') {
            Some(b) => match std::env::var(&tail[..b]) {
                Ok(v) if b > 0 => {
                    out.push_str(&v);
                    rest = &tail[b + 1..];
                }
                _ => {
                    out.push('%');
                    rest = tail;
                }
            },
            None => {
                out.push('%');
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    out
}

/// StartupApproved: an odd first byte means "disabled"; no value means enabled.
pub fn approved_enabled(bytes: Option<&[u8]>) -> bool {
    bytes.and_then(|b| b.first()).is_none_or(|b| b & 1 == 0)
}

pub fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

pub fn xml_unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

/// Text of the first `<tag>` element. Enough for Task Scheduler XML.
pub fn xml_text(xml: &str, tag: &str) -> Option<String> {
    let a = xml.find(&format!("<{tag}>"))? + tag.len() + 2;
    let b = xml[a..].find(&format!("</{tag}>"))? + a;
    Some(xml_unescape(xml[a..b].trim()))
}

pub fn starts_with_windows(xml: &str) -> bool {
    ["LogonTrigger", "BootTrigger"].iter().any(|t| {
        xml.match_indices(&format!("<{t}")).any(|(i, m)| xml[i + m.len()..].starts_with(['>', ' ', '/']))
    })
}

/// Delay of every logon/boot trigger, as written in the task (empty = none).
pub fn start_delays(xml: &str) -> Vec<String> {
    let mut out = vec![];
    for t in ["LogonTrigger", "BootTrigger"] {
        for (i, m) in xml.match_indices(&format!("<{t}")) {
            let rest = &xml[i + m.len()..];
            if !rest.starts_with(['>', ' ', '/']) {
                continue;
            }
            // `<LogonTrigger />` has no body
            let head = rest.find('>').unwrap_or(0);
            let body = if rest[..head].ends_with('/') { "" } else { &rest[..rest.find(&format!("</{t}>")).unwrap_or(rest.len())] };
            out.push(xml_text(body, "Delay").unwrap_or_default());
        }
    }
    out
}

/// The one delay all start triggers share: Some(0) for none, None if they differ or can't be shown in seconds.
pub fn common_delay(xml: &str) -> Option<u32> {
    let all = start_delays(xml);
    let first = all.first()?;
    if all.iter().any(|d| d != first) {
        return None;
    }
    if first.is_empty() { Some(0) } else { parse_duration(first) }
}

pub fn also_scheduled(xml: &str) -> bool {
    ["<CalendarTrigger", "<TimeTrigger", "<Repetition>"].iter().any(|t| xml.contains(t))
}

/// "PT1H2M30S" -> 3750
pub fn parse_duration(s: &str) -> Option<u32> {
    let mut n = 0u32;
    let mut total = 0u32;
    for c in s.strip_prefix("PT")?.chars() {
        match c {
            '0'..='9' => n = n.checked_mul(10)?.checked_add(c as u32 - 48)?,
            'H' | 'M' | 'S' => {
                let k = if c == 'H' { 3600 } else if c == 'M' { 60 } else { 1 };
                total = total.checked_add(n.checked_mul(k)?)?;
                n = 0;
            }
            _ => return None,
        }
    }
    Some(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands() {
        let cam = r"C:\Program Files\NZXT CAM Beta\NZXT CAM Beta.exe";
        let ex = |p: &str| p == cam || p == r"C:\a\b.exe";
        assert_eq!(split_command(&format!("{cam} --startup"), ex), (cam.into(), "--startup".into()));
        assert_eq!(split_command(&format!("\"{cam}\" -a \"b c\""), ex), (cam.into(), "-a \"b c\"".into()));
        assert_eq!(split_command(r"C:\a\b x", ex), (r"C:\a\b.exe".into(), "x".into()));
        assert_eq!(split_command("gone.exe /x y", ex), ("gone.exe".into(), "/x y".into()));
        assert_eq!(split_command("", ex), (String::new(), String::new()));
    }

    #[test]
    fn approved() {
        assert!(approved_enabled(None));
        assert!(approved_enabled(Some(&[])));
        assert!(approved_enabled(Some(&[2, 0])));
        assert!(approved_enabled(Some(&[6])));
        assert!(!approved_enabled(Some(&[3, 0])));
        assert!(!approved_enabled(Some(&[7])));
    }

    #[test]
    fn xml() {
        let raw = "\"a\" <b> & c";
        let x = format!("<Triggers><LogonTrigger id=\"1\"><Delay>PT30S</Delay></LogonTrigger></Triggers><Command>{}</Command>", xml_escape(raw));
        assert_eq!(xml_text(&x, "Command").unwrap(), raw);
        assert_eq!(xml_text(&x, "Delay").as_deref().and_then(parse_duration), Some(30));
        assert!(starts_with_windows(&x));
        assert!(!starts_with_windows("<TimeTrigger></TimeTrigger><LogonTriggerX>"));
        assert_eq!(xml_text("<A>", "A"), None);
    }

    #[test]
    fn task_delays() {
        let a = "<LogonTrigger id=\"x\"><Delay>PT1M</Delay></LogonTrigger><CalendarTrigger></CalendarTrigger>";
        assert_eq!(common_delay(a), Some(60));
        assert!(also_scheduled(a));
        assert_eq!(common_delay("<BootTrigger /><LogonTrigger><Enabled>true</Enabled></LogonTrigger>"), Some(0));
        assert!(!also_scheduled("<BootTrigger />"));
        assert_eq!(common_delay("<BootTrigger /><LogonTrigger><Delay>PT5S</Delay></LogonTrigger>"), None);
        assert_eq!(common_delay("<BootTrigger><Delay>P1D</Delay></BootTrigger>"), None);
        assert_eq!(common_delay("<TimeTrigger></TimeTrigger>"), None);
    }

    #[test]
    fn durations_and_env() {
        assert_eq!(parse_duration("PT1H2M30S"), Some(3750));
        assert_eq!(parse_duration("P1D"), None);
        assert_eq!(expand_env("100% %NO_SUCH_VAR_1% x"), "100% %NO_SUCH_VAR_1% x");
        assert_eq!(expand_env("%SystemRoot%\\x"), format!("{}\\x", std::env::var("SystemRoot").unwrap()));
    }
}
