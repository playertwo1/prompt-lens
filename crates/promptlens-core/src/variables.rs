//! Variáveis vivas de template (`{{branch}}`, `{{workspace}}`, `{{clipboard}}`, `{{date}}`,
//! `{{time}}`, `{{datetime}}`, `{{selection}}`, `{{cursor}}`).
//!
//! Valem para regras, estruturas e prompts, e são expandidas **antes da entrega**. O casamento
//! ignora maiúsculas/minúsculas e espaços internos (`{{ Branch }}` = `{{branch}}`). Variável
//! desconhecida, ou conhecida mas sem valor, fica como o usuário escreveu: nunca some em silêncio.

use crate::rules::Structure;
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::Path;
use unicode_segmentation::UnicodeSegmentation;

/// Valores atuais das variáveis. `None` = indisponível (o texto da variável é preservado).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Variables {
    pub branch: Option<String>,
    pub workspace: Option<String>,
    pub clipboard: Option<String>,
    pub date: Option<String>,
    pub time: Option<String>,
    pub datetime: Option<String>,
    pub selection: Option<String>,
    /// Variáveis nomeadas extras (ex.: grupos de captura de gatilhos regex).
    /// Variáveis vivas nativas (`branch`, `workspace`, `clipboard`, `date`, `time`, `datetime`,
    /// `selection`) têm precedência explícita sobre este mapa.
    pub custom: BTreeMap<String, String>,
}

impl Variables {
    /// `branch` e `workspace` vêm da pasta do projeto; o clipboard é informado por quem chama
    /// (a UI lê o clipboard na thread dela). Lê `.git/HEAD` diretamente sem spawnar `git`.
    pub fn from_project(
        root: Option<&Path>,
        workspace_name: &str,
        clipboard: Option<String>,
    ) -> Self {
        let branch = root.and_then(read_branch_fast);
        let workspace = if !workspace_name.trim().is_empty() {
            Some(workspace_name.trim().to_string())
        } else {
            root.and_then(|r| r.file_name())
                .map(|n| n.to_string_lossy().into_owned())
        };
        Self {
            branch,
            workspace,
            clipboard,
            date: None,
            time: None,
            datetime: None,
            selection: None,
            custom: BTreeMap::new(),
        }
    }

    /// Preenche `date` (`YYYY-MM-DD`), `time` (`HH:MM`) e `datetime` (`YYYY-MM-DD HH:MM`) com o
    /// relógio atual.
    pub fn with_now(mut self) -> Self {
        let (date, time, datetime) = current_date_time();
        self.date = Some(date);
        self.time = Some(time);
        self.datetime = Some(datetime);
        self
    }

    /// Vincula variáveis nomeadas extras (ex.: grupos de captura de gatilho regex), normalizando
    /// os nomes para minúsculas. Variáveis vivas nativas continuam tendo precedência explícita.
    pub fn with_captures<I, K, V>(mut self, captures: I) -> Self
    where
        I: IntoIterator<Item = (K, V)>,
        K: Into<String>,
        V: Into<String>,
    {
        for (k, v) in captures {
            let key = k.into().trim().to_ascii_lowercase();
            if !key.is_empty() {
                self.custom.insert(key, v.into());
            }
        }
        self
    }

    fn value(&self, name: &str) -> Option<&str> {
        match name {
            "branch" => self.branch.as_deref(),
            "workspace" => self.workspace.as_deref(),
            "clipboard" => self.clipboard.as_deref(),
            "date" => self.date.as_deref(),
            "time" => self.time.as_deref(),
            "datetime" => self.datetime.as_deref(),
            "selection" => self.selection.as_deref(),
            other => self.custom.get(other).map(String::as_str),
        }
    }
}

/// Retorna `true` se o texto mencionar `{{clipboard}}` (incluindo com modificadores de pipe,
/// ignorando maiúsculas e espaços).
pub fn mentions_clipboard(text: &str) -> bool {
    mentions_clipboard_inner(text, &|_| None, 0, &mut Vec::new())
}

/// Retorna `true` se o texto ou algum snippet aninhado (`{{snippet:...}}`, até profundidade 4)
/// mencionar `{{clipboard}}` (com ou sem modificadores).
pub fn mentions_clipboard_with_snippets<'a>(
    text: &str,
    lookup: &dyn Fn(&str) -> Option<&'a str>,
) -> bool {
    mentions_clipboard_inner(text, lookup, 0, &mut Vec::new())
}

const MAX_SNIPPET_NESTING_DEPTH: usize = 4;

fn mentions_clipboard_inner<'a>(
    text: &str,
    lookup: &dyn Fn(&str) -> Option<&'a str>,
    depth: usize,
    stack: &mut Vec<String>,
) -> bool {
    let mut rest = text;
    while let Some(start) = rest.find("{{") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            break;
        };
        let inner = after[..end].trim();
        let (head, _) = split_head_and_modifiers(inner);
        let head_trim = head.trim();
        if head_trim.eq_ignore_ascii_case("clipboard") {
            return true;
        }
        if depth < MAX_SNIPPET_NESTING_DEPTH
            && let Some(target) = parse_snippet_target(head_trim)
        {
            let key = target.to_ascii_lowercase();
            if !stack.contains(&key)
                && let Some(nested) = lookup(target)
            {
                stack.push(key);
                let found = mentions_clipboard_inner(nested, lookup, depth + 1, stack);
                stack.pop();
                if found {
                    return true;
                }
            }
        }
        rest = &after[end + 2..];
    }
    false
}

/// Retorna `(date, time, datetime)` no formato `YYYY-MM-DD`, `HH:MM` e `YYYY-MM-DD HH:MM`.
pub fn current_date_time() -> (String, String, String) {
    format_date_time_parts(current_date_time_parts())
}

fn format_date_time_parts((y, mo, d, h, mi): (i32, u8, u8, u8, u8)) -> (String, String, String) {
    let date = format!("{y:04}-{mo:02}-{d:02}");
    let time = format!("{h:02}:{mi:02}");
    let datetime = format!("{date} {time}");
    (date, time, datetime)
}

#[cfg(windows)]
fn current_date_time_parts() -> (i32, u8, u8, u8, u8) {
    #[repr(C)]
    #[derive(Default)]
    struct SystemTimeWin {
        w_year: u16,
        w_month: u16,
        w_day_of_week: u16,
        w_day: u16,
        w_hour: u16,
        w_minute: u16,
        w_second: u16,
        w_milliseconds: u16,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetLocalTime(lp_system_time: *mut SystemTimeWin);
    }
    let mut st = SystemTimeWin::default();
    // SAFETY: `GetLocalTime` writes into a valid, aligned `SYSTEMTIME` struct.
    unsafe {
        GetLocalTime(&mut st);
    }
    (
        i32::from(st.w_year),
        st.w_month as u8,
        st.w_day as u8,
        st.w_hour as u8,
        st.w_minute as u8,
    )
}

#[cfg(not(windows))]
fn current_date_time_parts() -> (i32, u8, u8, u8, u8) {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    unix_secs_to_utc_parts(secs)
}

fn unix_secs_to_utc_parts(secs: i64) -> (i32, u8, u8, u8, u8) {
    let days = secs.div_euclid(86_400);
    let secs_of_day = secs.rem_euclid(86_400);
    let hour = (secs_of_day / 3_600) as u8;
    let minute = ((secs_of_day % 3_600) / 60) as u8;

    let (year, month, day) = civil_from_days(days);
    (year, month, day, hour, minute)
}

fn civil_from_days(days: i64) -> (i32, u8, u8) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u8;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u8;
    let year = (y + i64::from(month <= 2)) as i32;
    (year, month, day)
}

fn days_from_civil(year: i32, month: u8, day: u8) -> i64 {
    let y = i64::from(year) - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400) as u64;
    let m = u64::from(month);
    let d = u64::from(day);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + (doe as i64) - 719_468
}

fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

fn weekday_name(year: i32, month: u8, day: u8) -> &'static str {
    // 1970-01-01 was Thursday (index 4 where 0 = Sunday).
    let days = days_from_civil(year, month, day);
    match (days + 4).rem_euclid(7) {
        0 => "Sunday",
        1 => "Monday",
        2 => "Tuesday",
        3 => "Wednesday",
        4 => "Thursday",
        5 => "Friday",
        _ => "Saturday",
    }
}

fn parse_base_date_time(vars: &Variables) -> Option<(i32, u8, u8, u8, u8)> {
    let date_str = vars
        .date
        .as_deref()
        .or_else(|| vars.datetime.as_deref().and_then(|dt| dt.split(' ').next()));
    let time_str = vars
        .time
        .as_deref()
        .or_else(|| vars.datetime.as_deref().and_then(|dt| dt.split(' ').nth(1)));

    let ds = date_str?;
    let mut parts = ds.split('-');
    let y = parts.next()?.parse::<i32>().ok()?;
    let mo = parts.next()?.parse::<u8>().ok()?;
    let d = parts.next()?.parse::<u8>().ok()?;
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) {
        return None;
    }

    let (h, mi) = if let Some(ts) = time_str {
        let mut parts = ts.split(':');
        let h = parts.next().and_then(|p| p.parse::<u8>().ok()).unwrap_or(0);
        let mi = parts.next().and_then(|p| p.parse::<u8>().ok()).unwrap_or(0);
        (h.min(23), mi.min(59))
    } else {
        (0, 0)
    };
    Some((y, mo, d, h, mi))
}

const MIN_DATE_YEAR: i32 = 1;
const MAX_DATE_YEAR: i32 = 9_999;

fn apply_date_offset(
    (mut y, mut mo, mut d, h, mi): (i32, u8, u8, u8, u8),
    offset_spec: &str,
) -> Option<(i32, u8, u8, u8, u8)> {
    let spec = offset_spec.trim();
    if spec.is_empty() {
        return None;
    }
    if !(MIN_DATE_YEAR..=MAX_DATE_YEAR).contains(&y) {
        return None;
    }
    let mut total_secs: i64 = 0;
    let mut month_delta: i64 = 0;
    let mut any_part = false;
    for part in spec.split_whitespace() {
        let mut chars = part.chars();
        let unit = chars.next_back()?;
        if !unit.is_ascii() {
            return None;
        }
        let num_str = chars.as_str();
        if num_str.is_empty() {
            return None;
        }
        let num: i64 = num_str.parse().ok()?;
        any_part = true;
        match unit {
            's' | 'S' => total_secs = total_secs.checked_add(num)?,
            'm' => total_secs = total_secs.checked_add(num.checked_mul(60)?)?,
            'h' | 'H' => total_secs = total_secs.checked_add(num.checked_mul(3_600)?)?,
            'd' | 'D' => total_secs = total_secs.checked_add(num.checked_mul(86_400)?)?,
            'w' | 'W' => total_secs = total_secs.checked_add(num.checked_mul(7 * 86_400)?)?,
            'M' => month_delta = month_delta.checked_add(num)?,
            'y' | 'Y' => {
                let months = num.checked_mul(12)?;
                month_delta = month_delta.checked_add(months)?;
            }
            _ => return None,
        }
    }
    if !any_part {
        return None;
    }

    if month_delta != 0 {
        let total_months = i64::from(y)
            .checked_mul(12)?
            .checked_add(i64::from(mo - 1))?
            .checked_add(month_delta)?;
        let next_y = i32::try_from(total_months.div_euclid(12)).ok()?;
        if !(MIN_DATE_YEAR..=MAX_DATE_YEAR).contains(&next_y) {
            return None;
        }
        y = next_y;
        mo = (total_months.rem_euclid(12) + 1) as u8;
        d = d.min(days_in_month(y, mo));
    }

    let base_secs = days_from_civil(y, mo, d)
        .checked_mul(86_400)?
        .checked_add(i64::from(h) * 3_600)?
        .checked_add(i64::from(mi) * 60)?;
    let shifted = base_secs.checked_add(total_secs)?;
    let parts = unix_secs_to_utc_parts(shifted);
    if !(MIN_DATE_YEAR..=MAX_DATE_YEAR).contains(&parts.0) {
        return None;
    }
    Some(parts)
}

fn format_custom_date_time((y, mo, d, h, mi): (i32, u8, u8, u8, u8), fmt: &str) -> String {
    let mut out = String::with_capacity(fmt.len() + 8);
    let bytes = fmt.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let rest = &fmt[i..];
        if rest.starts_with("YYYY") {
            out.push_str(&format!("{y:04}"));
            i += 4;
        } else if rest.starts_with("dddd") {
            out.push_str(weekday_name(y, mo, d));
            i += 4;
        } else if rest.starts_with("MM") {
            out.push_str(&format!("{mo:02}"));
            i += 2;
        } else if rest.starts_with("DD") {
            out.push_str(&format!("{d:02}"));
            i += 2;
        } else if rest.starts_with("HH") {
            out.push_str(&format!("{h:02}"));
            i += 2;
        } else if rest.starts_with("mm") {
            out.push_str(&format!("{mi:02}"));
            i += 2;
        } else if rest.starts_with("ss") {
            out.push_str("00");
            i += 2;
        } else if rest.starts_with("%Y") {
            out.push_str(&format!("{y:04}"));
            i += 2;
        } else if rest.starts_with("%m") {
            out.push_str(&format!("{mo:02}"));
            i += 2;
        } else if rest.starts_with("%d") {
            out.push_str(&format!("{d:02}"));
            i += 2;
        } else if rest.starts_with("%H") {
            out.push_str(&format!("{h:02}"));
            i += 2;
        } else if rest.starts_with("%M") {
            out.push_str(&format!("{mi:02}"));
            i += 2;
        } else if rest.starts_with("%S") {
            out.push_str("00");
            i += 2;
        } else if rest.starts_with("%A") {
            out.push_str(weekday_name(y, mo, d));
            i += 2;
        } else {
            let ch = rest.chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn generate_uuid_v4() -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);

    let mut h1 = RandomState::new().build_hasher();
    h1.write_u64(seq);
    h1.write_u128(nanos);
    let hi = h1.finish();

    let mut h2 = RandomState::new().build_hasher();
    h2.write_u64(hi.rotate_left(17) ^ seq);
    h2.write_u128(nanos.wrapping_mul(0x9e37_79b9_7f4a_7c15));
    let lo = h2.finish();

    let mut bytes = [0u8; 16];
    bytes[..8].copy_from_slice(&hi.to_be_bytes());
    bytes[8..].copy_from_slice(&lo.to_be_bytes());
    // RFC 4122 version 4 and variant 10xx.
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;

    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0],
        bytes[1],
        bytes[2],
        bytes[3],
        bytes[4],
        bytes[5],
        bytes[6],
        bytes[7],
        bytes[8],
        bytes[9],
        bytes[10],
        bytes[11],
        bytes[12],
        bytes[13],
        bytes[14],
        bytes[15],
    )
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

pub(crate) fn split_head_and_modifiers(inner: &str) -> (&str, Vec<&str>) {
    let bytes = inner.as_bytes();
    let mut quote: Option<u8> = None;
    let mut escaped = false;
    let mut splits = Vec::new();
    for (idx, &b) in bytes.iter().enumerate() {
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == q {
                quote = None;
            }
        } else if b == b'"' || b == b'\'' {
            quote = Some(b);
        } else if b == b'|' {
            splits.push(idx);
        }
    }
    if splits.is_empty() {
        return (inner.trim(), Vec::new());
    }
    let head = inner[..splits[0]].trim();
    let mut mods = Vec::with_capacity(splits.len());
    for i in 0..splits.len() {
        let start = splits[i] + 1;
        let end = splits.get(i + 1).copied().unwrap_or(inner.len());
        mods.push(inner[start..end].trim());
    }
    (head, mods)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TokenModifier {
    Uppercase,
    Lowercase,
    Trim,
    PercentEncode,
}

impl TokenModifier {
    pub(crate) fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.eq_ignore_ascii_case("uppercase") {
            Some(Self::Uppercase)
        } else if trimmed.eq_ignore_ascii_case("lowercase") {
            Some(Self::Lowercase)
        } else if trimmed.eq_ignore_ascii_case("trim") {
            Some(Self::Trim)
        } else if trimmed.eq_ignore_ascii_case("percent-encode") {
            Some(Self::PercentEncode)
        } else {
            None
        }
    }

    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Uppercase => "uppercase",
            Self::Lowercase => "lowercase",
            Self::Trim => "trim",
            Self::PercentEncode => "percent-encode",
        }
    }
}

fn apply_modifiers(mut value: String, modifiers: &[&str]) -> Option<String> {
    for raw in modifiers {
        match TokenModifier::parse(raw)? {
            TokenModifier::Uppercase => value = value.to_uppercase(),
            TokenModifier::Lowercase => value = value.to_lowercase(),
            TokenModifier::Trim => value = value.trim().to_string(),
            TokenModifier::PercentEncode => value = percent_encode(&value),
        }
    }
    Some(value)
}

fn parse_snippet_target(head: &str) -> Option<&str> {
    let (prefix, rest) = head.split_once(':')?;
    if !prefix.trim().eq_ignore_ascii_case("snippet") {
        return None;
    }
    let target = rest.trim();
    if target.is_empty() {
        None
    } else {
        Some(target)
    }
}

pub(crate) fn parse_quoted_key_value_attrs(attrs: &str) -> Option<Vec<(&str, String)>> {
    let bytes = attrs.as_bytes();
    let mut i = 0usize;
    let mut out = Vec::new();

    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let key_start = i;
        while i < bytes.len()
            && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'-' || bytes[i] == b'_')
        {
            i += 1;
        }
        if i == key_start || i >= bytes.len() || bytes[i] != b'=' {
            return None;
        }
        let key = &attrs[key_start..i];
        i += 1;
        if i >= bytes.len() || !matches!(bytes[i], b'"' | b'\'') {
            return None;
        }
        let quote = bytes[i] as char;
        i += 1;
        let mut value = String::new();
        let mut closed = false;
        let mut chars = attrs[i..].char_indices();
        while let Some((rel, ch)) = chars.next() {
            if ch == '\\' {
                let (_, next_ch) = chars.next()?;
                value.push(next_ch);
            } else if ch == quote {
                i += rel + ch.len_utf8();
                closed = true;
                break;
            } else {
                value.push(ch);
            }
        }
        if !closed {
            return None;
        }
        if i < bytes.len() && !bytes[i].is_ascii_whitespace() {
            return None;
        }
        out.push((key, value));
    }
    Some(out)
}

fn parse_token_attributes(attrs: &str) -> Option<(Option<String>, Option<String>)> {
    let mut offset: Option<String> = None;
    let mut format: Option<String> = None;

    for (key, value) in parse_quoted_key_value_attrs(attrs)? {
        if key.eq_ignore_ascii_case("offset") {
            offset = Some(value);
        } else if key.eq_ignore_ascii_case("format") {
            format = Some(value);
        } else {
            return None;
        }
    }
    Some((offset, format))
}

fn resolve_head<'a>(
    head: &str,
    vars: &Variables,
    lookup: &dyn Fn(&str) -> Option<&'a str>,
    depth: usize,
    stack: &mut Vec<String>,
) -> Option<String> {
    let head = head.trim();
    if head.is_empty() {
        return None;
    }

    if let Some(target) = parse_snippet_target(head) {
        if depth >= MAX_SNIPPET_NESTING_DEPTH {
            return None;
        }
        let key = target.to_ascii_lowercase();
        if stack.contains(&key) {
            return None;
        }
        let body = lookup(target)?;
        stack.push(key);
        let expanded = expand_inner(body, vars, lookup, depth + 1, stack);
        stack.pop();
        return Some(expanded);
    }

    let name_len = head
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'-')
        .count();
    let name = head[..name_len].to_ascii_lowercase();
    let tail = head[name_len..].trim();

    match name.as_str() {
        "uuid" if tail.is_empty() => Some(generate_uuid_v4()),
        "day" => {
            let base = parse_base_date_time(vars).unwrap_or_else(current_date_time_parts);
            let (offset, format) = parse_token_attributes(tail)?;
            if format.is_some() {
                return None;
            }
            let (y, mo, d, _, _) = if let Some(off) = offset.as_deref() {
                apply_date_offset(base, off)?
            } else {
                base
            };
            Some(weekday_name(y, mo, d).to_string())
        }
        "date" | "time" | "datetime" => {
            if tail.is_empty() {
                return vars.value(&name).map(str::to_string);
            }
            let base = parse_base_date_time(vars)?;
            let (offset, format) = parse_token_attributes(tail)?;
            let parts = if let Some(off) = offset.as_deref() {
                apply_date_offset(base, off)?
            } else {
                base
            };
            if let Some(fmt) = format.as_deref() {
                Some(format_custom_date_time(parts, fmt))
            } else {
                let (d, t, dt) = format_date_time_parts(parts);
                Some(match name.as_str() {
                    "date" => d,
                    "time" => t,
                    _ => dt,
                })
            }
        }
        _ if tail.is_empty() => vars.value(&name).map(str::to_string),
        _ => None,
    }
}

/// Branch atual lida de `.git/HEAD` (sobe pelas pastas; entende `.git` de worktree). HEAD
/// destacado ou ausente = `None`.
pub fn read_branch_fast(root: &Path) -> Option<String> {
    let start: Cow<'_, Path> = if root.is_absolute() {
        Cow::Borrowed(root)
    } else {
        std::fs::canonicalize(root)
            .map(Cow::Owned)
            .unwrap_or(Cow::Borrowed(root))
    };
    let dot_git = start
        .ancestors()
        .map(|a| a.join(".git"))
        .find(|g| g.exists())?;
    let git_dir = if dot_git.is_file() {
        let text = std::fs::read_to_string(&dot_git).ok()?;
        let target = text.lines().find_map(|l| l.strip_prefix("gitdir:"))?.trim();
        let target = Path::new(target);
        if target.is_absolute() {
            target.to_path_buf()
        } else {
            dot_git.parent()?.join(target)
        }
    } else {
        dot_git
    };
    let head = std::fs::read_to_string(git_dir.join("HEAD")).ok()?;
    let name = head.trim().strip_prefix("ref: refs/heads/")?.trim();
    Some(name.to_string()).filter(|n| !n.is_empty())
}

/// Expande as variáveis conhecidas em `text`. Uma passada só: o valor inserido não é
/// reexpandido (um clipboard com `{{branch}}` entra literalmente).
pub fn expand(text: &str, vars: &Variables) -> String {
    expand_inner(text, vars, &|_| None, 0, &mut Vec::new())
}

/// Expande variáveis vivas e referências de snippets aninhados (`{{snippet:...}}`, até
/// profundidade 4, com detecção de ciclos).
pub fn expand_with_snippets<'a>(
    text: &str,
    vars: &Variables,
    lookup: &dyn Fn(&str) -> Option<&'a str>,
) -> String {
    expand_inner(text, vars, lookup, 0, &mut Vec::new())
}

/// Como [`expand_with_snippets`], mas pré-popula a pilha de ciclo com identificadores do snippet raiz.
pub fn expand_with_snippets_seeded<'a>(
    text: &str,
    vars: &Variables,
    seed_keys: &[&str],
    lookup: &dyn Fn(&str) -> Option<&'a str>,
) -> String {
    let mut stack: Vec<String> = seed_keys
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    expand_inner(text, vars, lookup, 0, &mut stack)
}

/// Expande apenas referências de snippets aninhados (`{{snippet:...}}`, até profundidade 4,
/// com proteção contra ciclos), preservando todos os demais tokens (incluindo formulários
/// `{{input:...}}`, `{{select:...}}` e variáveis vivas) intactos.
pub fn inline_snippets_seeded<'a>(
    text: &str,
    seed_keys: &[&str],
    lookup: &dyn Fn(&str) -> Option<&'a str>,
) -> String {
    let mut stack: Vec<String> = seed_keys
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    inline_snippets_inner(text, lookup, 0, &mut stack)
}

fn inline_snippets_inner<'a>(
    text: &str,
    lookup: &dyn Fn(&str) -> Option<&'a str>,
    depth: usize,
    stack: &mut Vec<String>,
) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        match after.find("}}") {
            Some(end) => {
                let inner = &after[..end];
                let (head, modifiers) = split_head_and_modifiers(inner);
                let mut replaced = None;
                if let Some(target) = parse_snippet_target(head)
                    && depth < MAX_SNIPPET_NESTING_DEPTH
                    && modifiers.iter().all(|m| TokenModifier::parse(m).is_some())
                {
                    let key = target.to_ascii_lowercase();
                    if !stack.contains(&key)
                        && let Some(body) = lookup(target)
                    {
                        stack.push(key);
                        let inlined = inline_snippets_inner(body, lookup, depth + 1, stack);
                        stack.pop();
                        replaced = Some(inlined);
                    }
                }
                match replaced {
                    Some(value) => out.push_str(&value),
                    None => out.push_str(&rest[start..start + 2 + end + 2]),
                }
                rest = &after[end + 2..];
            }
            None => {
                out.push_str(&rest[start..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

fn expand_inner<'a>(
    text: &str,
    vars: &Variables,
    lookup: &dyn Fn(&str) -> Option<&'a str>,
    depth: usize,
    stack: &mut Vec<String>,
) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        match after.find("}}") {
            Some(end) => {
                let inner = &after[..end];
                let (head, modifiers) = split_head_and_modifiers(inner);
                let resolved = resolve_head(head, vars, lookup, depth, stack)
                    .and_then(|val| apply_modifiers(val, &modifiers));
                match resolved {
                    Some(value) => out.push_str(&value),
                    None => out.push_str(&rest[start..start + 2 + end + 2]),
                }
                rest = &after[end + 2..];
            }
            None => {
                out.push_str(&rest[start..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

/// Remove o primeiro marcador `{{cursor}}` (case-insensitive, ignorando espaços internos) e
/// devolve `(texto_limpo, Some(byte_offset))`. Se não houver marcador, devolve `(text, None)`.
pub fn extract_cursor(text: &str) -> (String, Option<usize>) {
    let mut rest = text;
    let mut prefix_len = 0usize;
    while let Some(start) = rest.find("{{") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            break;
        };
        if after[..end].trim().eq_ignore_ascii_case("cursor") {
            let offset = prefix_len + start;
            let tail = &after[end + 2..];
            let mut out = String::with_capacity(offset + tail.len());
            out.push_str(&text[..offset]);
            out.push_str(tail);
            return (out, Some(offset));
        }
        let advance = start + 2 + end + 2;
        prefix_len += advance;
        rest = &rest[advance..];
    }
    (text.to_string(), None)
}

/// Conta quantos passos de seta esquerda (`Left Arrow`) movem o cursor do fim de `text`
/// até `cursor_offset`, tratando cada grapheme cluster estendido (multi-byte UTF-8, acentos
/// combinados, emojis e pares `\r\n`) como um único passo.
pub fn cursor_rewind_steps(text: &str, cursor_offset: Option<usize>) -> usize {
    let Some(offset) = cursor_offset else {
        return 0;
    };
    text.get(offset..)
        .map_or(0, |tail| tail.graphemes(true).count())
}

/// Expande cada texto de uma lista (regras aplicáveis).
pub fn expand_all(texts: &[String], vars: &Variables) -> Vec<String> {
    texts.iter().map(|t| expand(t, vars)).collect()
}

/// Estrutura com as variáveis expandidas nos cabeçalhos e no rótulo.
pub fn expand_structure(structure: &Structure, vars: &Variables) -> Structure {
    Structure {
        id: structure.id.clone(),
        label: expand(&structure.label, vars),
        sections: structure.sections.iter().map(|s| expand(s, vars)).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars() -> Variables {
        Variables {
            branch: Some("feat/x".into()),
            workspace: Some("prompt-lens".into()),
            clipboard: Some("CLIP".into()),
            date: Some("2026-12-13".into()),
            time: Some("14:35".into()),
            datetime: Some("2026-12-13 14:35".into()),
            selection: Some("let x = 1;".into()),
            custom: BTreeMap::new(),
        }
    }

    #[test]
    fn expands_case_insensitively_and_trims_inner_spaces() {
        let out = expand(
            "{{branch}} {{ BRANCH }} {{  Workspace}} {{clipboard }}",
            &vars(),
        );
        assert_eq!(out, "feat/x feat/x prompt-lens CLIP");
    }

    #[test]
    fn unknown_or_unavailable_variables_are_kept_verbatim() {
        let partial = Variables {
            branch: None,
            ..vars()
        };
        assert_eq!(
            expand("a {{ nope }} b {{Branch}}", &partial),
            "a {{ nope }} b {{Branch}}"
        );
        assert_eq!(expand("aberto {{branch", &vars()), "aberto {{branch");
        assert_eq!(
            expand("sem variáveis é ção", &vars()),
            "sem variáveis é ção"
        );
    }

    #[test]
    fn inserted_values_are_not_expanded_again() {
        let v = Variables {
            clipboard: Some("{{branch}}".into()),
            ..vars()
        };
        assert_eq!(expand("{{clipboard}}", &v), "{{branch}}");
    }

    #[test]
    fn expands_rules_and_structures() {
        let rules = expand_all(&["Work on {{branch}}".to_string()], &vars());
        assert_eq!(rules, ["Work on feat/x"]);
        let s = Structure {
            id: "x".into(),
            label: "{{workspace}}".into(),
            sections: vec!["Goal ({{branch}})".into()],
        };
        let out = expand_structure(&s, &vars());
        assert_eq!(
            (out.label.as_str(), out.sections[0].as_str()),
            ("prompt-lens", "Goal (feat/x)")
        );
    }

    #[test]
    fn fast_branch_reads_head_without_git() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("repo");
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        std::fs::create_dir_all(repo.join("src")).unwrap();
        std::fs::write(repo.join(".git").join("HEAD"), "ref: refs/heads/feat/p5\n").unwrap();
        assert_eq!(
            read_branch_fast(&repo.join("src")).as_deref(),
            Some("feat/p5")
        );
        let v = Variables::from_project(Some(&repo), "", Some("c".into()));
        assert_eq!(
            (
                v.branch.as_deref(),
                v.workspace.as_deref(),
                v.clipboard.as_deref()
            ),
            (Some("feat/p5"), Some("repo"), Some("c"))
        );
        std::fs::write(repo.join(".git").join("HEAD"), "0123456789abcdef\n").unwrap();
        assert_eq!(read_branch_fast(&repo), None, "HEAD destacado");

        // Linked worktree (`.git` file pointing via relative `gitdir:`)
        let wt_gitdir = dir.path().join("common_git").join("worktrees").join("wt1");
        std::fs::create_dir_all(&wt_gitdir).unwrap();
        std::fs::write(wt_gitdir.join("HEAD"), "ref: refs/heads/feat/worktree\n").unwrap();
        let wt = dir.path().join("wt1");
        std::fs::create_dir_all(wt.join("nested/sub")).unwrap();
        std::fs::write(wt.join(".git"), "gitdir: ../common_git/worktrees/wt1\n").unwrap();
        assert_eq!(
            read_branch_fast(&wt.join("nested/sub")).as_deref(),
            Some("feat/worktree")
        );
        let v_from = Variables::from_project(Some(&wt), "", None);
        assert_eq!(v_from.branch.as_deref(), Some("feat/worktree"));
    }

    #[test]
    fn read_branch_fast_handles_nested_dirs_worktrees_and_detached_head() {
        let dir = tempfile::tempdir().unwrap();
        // Normal repo + nested subdirectory (fake .git without objects/refs proves no `git` spawn)
        let repo = dir.path().join("main-repo");
        let nested = repo.join("crates").join("core").join("src");
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(
            repo.join(".git").join("HEAD"),
            "ref: refs/heads/feature/fast-head\n",
        )
        .unwrap();
        assert_eq!(
            read_branch_fast(&repo).as_deref(),
            Some("feature/fast-head")
        );
        assert_eq!(
            read_branch_fast(&nested).as_deref(),
            Some("feature/fast-head")
        );

        // Variables::from_project reads HEAD without spawning git
        let vars = Variables::from_project(Some(&nested), "", None);
        assert_eq!(vars.branch.as_deref(), Some("feature/fast-head"));

        // Linked worktree with absolute gitdir
        let wt_gitdir_abs = repo.join(".git").join("worktrees").join("wt-abs");
        std::fs::create_dir_all(&wt_gitdir_abs).unwrap();
        std::fs::write(wt_gitdir_abs.join("HEAD"), "ref: refs/heads/wt/abs\n").unwrap();
        let wt_abs = dir.path().join("wt-abs");
        let wt_abs_nested = wt_abs.join("sub").join("dir");
        std::fs::create_dir_all(&wt_abs_nested).unwrap();
        std::fs::write(
            wt_abs.join(".git"),
            format!("gitdir: {}\n", wt_gitdir_abs.display()),
        )
        .unwrap();
        assert_eq!(read_branch_fast(&wt_abs).as_deref(), Some("wt/abs"));
        assert_eq!(read_branch_fast(&wt_abs_nested).as_deref(), Some("wt/abs"));

        // Linked worktree with relative gitdir
        let wt_gitdir_rel = repo.join(".git").join("worktrees").join("wt-rel");
        std::fs::create_dir_all(&wt_gitdir_rel).unwrap();
        std::fs::write(wt_gitdir_rel.join("HEAD"), "ref: refs/heads/wt/rel\n").unwrap();
        let wt_rel = dir.path().join("wt-rel");
        std::fs::create_dir_all(&wt_rel).unwrap();
        std::fs::write(
            wt_rel.join(".git"),
            "gitdir: ../main-repo/.git/worktrees/wt-rel\n",
        )
        .unwrap();
        assert_eq!(read_branch_fast(&wt_rel).as_deref(), Some("wt/rel"));

        // Detached HEAD in worktree returns None
        std::fs::write(
            wt_gitdir_rel.join("HEAD"),
            "deadbeef0123456789abcdef0123456789abcdef\n",
        )
        .unwrap();
        assert_eq!(read_branch_fast(&wt_rel), None);
    }

    #[test]
    fn workspace_falls_back_to_the_folder_name() {
        let v = Variables::from_project(Some(Path::new("C:/tmp/meu-projeto")), "", None);
        assert_eq!(v.workspace.as_deref(), Some("meu-projeto"));
    }

    #[test]
    fn expands_date_time_datetime_and_selection() {
        let out = expand(
            "{{date}} {{ TIME }} {{ datetime }} :: {{Selection}}",
            &vars(),
        );
        assert_eq!(out, "2026-12-13 14:35 2026-12-13 14:35 :: let x = 1;");
    }

    #[test]
    fn unavailable_selection_is_preserved_verbatim() {
        let v = Variables {
            selection: None,
            ..vars()
        };
        assert_eq!(expand("Review: {{selection}}", &v), "Review: {{selection}}");
    }

    #[test]
    fn single_pass_safety_applies_to_selection() {
        let v = Variables {
            selection: Some("{{date}} {{branch}}".into()),
            ..vars()
        };
        assert_eq!(expand("{{selection}}", &v), "{{date}} {{branch}}");
    }

    #[test]
    fn extract_cursor_strips_first_marker_and_returns_byte_offset() {
        assert_eq!(
            extract_cursor("Hello {{cursor}} world"),
            ("Hello  world".into(), Some(6))
        );
        assert_eq!(
            extract_cursor("Olá {{ CURSOR }}!"),
            ("Olá !".into(), Some("Olá ".len()))
        );
        assert_eq!(
            extract_cursor("a {{cursor}} b {{cursor}}"),
            ("a  b {{cursor}}".into(), Some(2))
        );
        assert_eq!(
            extract_cursor("{{branch}} {{cursor}}"),
            ("{{branch}} ".into(), Some(11))
        );
        assert_eq!(
            extract_cursor("no cursor here"),
            ("no cursor here".into(), None)
        );
        assert_eq!(
            extract_cursor("unclosed {{cursor"),
            ("unclosed {{cursor".into(), None)
        );
    }

    #[test]
    fn cursor_rewind_steps_counts_extended_graphemes_after_cursor() {
        let (clean, offset) = extract_cursor("Hello {{cursor}}world");
        assert_eq!(clean, "Hello world");
        assert_eq!(cursor_rewind_steps(&clean, offset), 5);

        // Precomposed and decomposed UTF-8 accents each count as one grapheme.
        let (clean, offset) = extract_cursor("Olá {{cursor}}café");
        assert_eq!(cursor_rewind_steps(&clean, offset), 4);
        let (clean, offset) = extract_cursor("a{{cursor}}e\u{0301}!");
        assert_eq!(cursor_rewind_steps(&clean, offset), 2);

        // Single emoji and multi-codepoint ZWJ emoji sequences each count as one grapheme.
        let (clean, offset) = extract_cursor("hi {{cursor}}🚀!");
        assert_eq!(cursor_rewind_steps(&clean, offset), 2);
        let (clean, offset) = extract_cursor("x{{cursor}}👨‍👩‍👧‍👦");
        assert_eq!(cursor_rewind_steps(&clean, offset), 1);

        // CRLF newline pairs count as a single grapheme cluster.
        let (clean, offset) = extract_cursor("line1{{cursor}}\r\nline2");
        assert_eq!(cursor_rewind_steps(&clean, offset), 6);
        let (clean, offset) = extract_cursor("line1{{cursor}}\r\n");
        assert_eq!(cursor_rewind_steps(&clean, offset), 1);
        let (clean, offset) = extract_cursor("line1{{cursor}}\nline2");
        assert_eq!(cursor_rewind_steps(&clean, offset), 6);

        // Trailing marker and absent marker require zero rewind steps.
        let (clean, offset) = extract_cursor("Hello {{cursor}}");
        assert_eq!(cursor_rewind_steps(&clean, offset), 0);
        let (clean, offset) = extract_cursor("no cursor here");
        assert_eq!(cursor_rewind_steps(&clean, offset), 0);

        // Out-of-bounds or non-char-boundary offsets safely return zero.
        assert_eq!(cursor_rewind_steps("café", Some(100)), 0);
        assert_eq!(cursor_rewind_steps("café", Some(4)), 0);
    }

    #[test]
    fn unix_secs_formats_expected_date_and_time() {
        // 2026-12-13 14:35:00 UTC = 1797172500
        let parts = unix_secs_to_utc_parts(1_797_172_500);
        assert_eq!(parts, (2026, 12, 13, 14, 35));
        assert_eq!(
            format_date_time_parts(parts),
            (
                "2026-12-13".to_string(),
                "14:35".to_string(),
                "2026-12-13 14:35".to_string()
            )
        );
        // Leap day 2024-02-29 00:00:00 UTC = 1709164800
        assert_eq!(unix_secs_to_utc_parts(1_709_164_800), (2024, 2, 29, 0, 0));
    }

    #[test]
    fn with_now_populates_formatted_date_time_fields() {
        let v = Variables::default().with_now();
        let date = v.date.as_deref().unwrap();
        let time = v.time.as_deref().unwrap();
        let datetime = v.datetime.as_deref().unwrap();
        assert_eq!(date.len(), 10);
        assert_eq!(time.len(), 5);
        assert_eq!(datetime, format!("{date} {time}"));
    }

    #[test]
    fn pipe_modifiers_chain_and_preserve_unknown_modifiers_literally() {
        let v = Variables {
            clipboard: Some("  Hello World / café  ".into()),
            ..Default::default()
        };
        assert_eq!(
            expand("{{clipboard | trim | lowercase}}", &v),
            "hello world / café"
        );
        assert_eq!(
            expand("{{clipboard | trim | uppercase}}", &v),
            "HELLO WORLD / CAFÉ"
        );
        assert_eq!(
            expand("{{clipboard | trim | percent-encode}}", &v),
            "Hello%20World%20%2F%20caf%C3%A9"
        );
        // Unknown modifier keeps the token literal.
        assert_eq!(expand("{{clipboard | nope}}", &v), "{{clipboard | nope}}");
        assert!(mentions_clipboard("Use {{ clipboard | uppercase }}"));
        assert!(mentions_clipboard("Use {{Clipboard | trim | lowercase}}"));
        assert!(!mentions_clipboard("Use {{branch | uppercase}}"));
    }

    #[test]
    fn date_offsets_handle_month_and_leap_year_boundaries_and_custom_formats() {
        let leap = Variables {
            date: Some("2024-02-28".into()),
            time: Some("22:30".into()),
            datetime: Some("2024-02-28 22:30".into()),
            ..Default::default()
        };
        assert_eq!(expand("{{date offset=\"+1d\"}}", &leap), "2024-02-29");
        assert_eq!(expand("{{date offset=\"+2d\"}}", &leap), "2024-03-01");
        assert_eq!(
            expand("{{date offset=\"+1d\" format=\"DD/MM/YYYY\"}}", &leap),
            "29/02/2024"
        );
        assert_eq!(
            expand(
                "{{datetime offset=\"+3h\" format=\"YYYY/MM/DD HH:mm\"}}",
                &leap
            ),
            "2024/02/29 01:30"
        );
        assert_eq!(expand("{{date offset=\"-2w\"}}", &leap), "2024-02-14");
        assert_eq!(expand("{{time offset=\"+1m\"}}", &leap), "22:31");
        assert_eq!(expand("{{day}}", &leap), "Wednesday");
        assert_eq!(
            expand("{{day offset=\"+1d\" | uppercase}}", &leap),
            "THURSDAY"
        );

        let non_leap = Variables {
            date: Some("2023-02-28".into()),
            ..Default::default()
        };
        assert_eq!(expand("{{date offset=\"+1d\"}}", &non_leap), "2023-03-01");
    }

    #[test]
    fn date_offsets_reject_multibyte_utf8_and_extreme_overflow_without_panicking() {
        let base = Variables {
            date: Some("2026-12-13".into()),
            time: Some("14:35".into()),
            datetime: Some("2026-12-13 14:35".into()),
            ..Default::default()
        };
        for invalid in [
            "{{date offset=\"+1mês\"}}",
            "{{date offset=\"+1🚀\"}}",
            "{{date offset=\"é\"}}",
            "{{date offset=\"+999999999999y\"}}",
            "{{date offset=\"-999999999999M\"}}",
            "{{date offset=\"+9223372036854775807d\"}}",
            "{{date offset=\"-9223372036854775808s\"}}",
            "{{date offset=\"+9000y\"}}",
            "{{date offset=\"-3000y\"}}",
        ] {
            assert_eq!(expand(invalid, &base), invalid);
        }
    }

    #[test]
    fn inline_snippets_preserves_form_tokens_and_respects_cycles() {
        let lookup = |name: &str| -> Option<&'static str> {
            match name {
                "child" => Some("Target={{input:branch}} Clip={{clipboard}}"),
                "loop" => Some("L={{snippet:loop}}"),
                _ => None,
            }
        };
        assert_eq!(
            inline_snippets_seeded("Run {{snippet:child}}", &["root"], &lookup),
            "Run Target={{input:branch}} Clip={{clipboard}}"
        );
        assert_eq!(
            inline_snippets_seeded("{{snippet:loop}}", &["loop"], &lookup),
            "{{snippet:loop}}"
        );
    }

    #[test]
    fn uuid_generates_valid_v4_and_nested_snippets_respect_depth_and_cycles() {
        let v = Variables::default();
        let u1 = expand("{{uuid}}", &v);
        let u2 = expand("{{uuid | uppercase}}", &v);
        assert_eq!(u1.len(), 36);
        assert_eq!(u1.as_bytes()[14], b'4');
        assert!(matches!(u1.as_bytes()[19], b'8' | b'9' | b'a' | b'b'));
        assert_ne!(u1.to_uppercase(), u2);

        let lookup = |name: &str| -> Option<&'static str> {
            match name {
                "sig" => Some("Best, {{snippet:team}}"),
                "team" => Some("PromptLens"),
                "loop_a" => Some("A->{{snippet:loop_b}}"),
                "loop_b" => Some("B->{{snippet:loop_a}}"),
                "d1" => Some("1:{{snippet:d2}}"),
                "d2" => Some("2:{{snippet:d3}}"),
                "d3" => Some("3:{{snippet:d4}}"),
                "d4" => Some("4:{{snippet:d5}}"),
                "d5" => Some("5"),
                _ => None,
            }
        };
        assert_eq!(
            expand_with_snippets("Hi {{snippet:sig | uppercase}}", &v, &lookup),
            "Hi BEST, PROMPTLENS"
        );
        // Cycle stays literal at the re-entrant reference.
        assert_eq!(
            expand_with_snippets("{{snippet:loop_a}}", &v, &lookup),
            "A->B->{{snippet:loop_a}}"
        );
        // Depth > 4 stays literal.
        assert_eq!(
            expand_with_snippets("{{snippet:d1}}", &v, &lookup),
            "1:2:3:4:{{snippet:d5}}"
        );
    }

    #[test]
    fn custom_captures_support_modifiers_single_pass_and_builtin_precedence() {
        let v = vars().with_captures([
            ("person", "  Ada Lovelace  "),
            ("inject", "{{branch}}"),
            ("branch", "shadowed-branch"),
            ("date", "1999-01-01"),
        ]);
        // Custom captures expand with pipe modifiers and case-insensitively.
        assert_eq!(
            expand(
                "Hello {{person | trim | uppercase}} ({{PERSON | trim}})",
                &v
            ),
            "Hello ADA LOVELACE (Ada Lovelace)"
        );
        // Captured values are never re-expanded.
        assert_eq!(expand("Literal: {{inject}}", &v), "Literal: {{branch}}");
        // Built-in live variables take explicit precedence over custom captures.
        assert_eq!(expand("{{branch}} on {{date}}", &v), "feat/x on 2026-12-13");
    }
}
