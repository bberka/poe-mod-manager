//! Text helpers ported from GgpXedit: AoText (brace blocks), JsonText,
//! HlslText (shader function bodies), FfxText (ffx shader bodies).

use regex::Regex;
use std::sync::OnceLock;

/// Find the matching `}` for the `{` at `open`. Skips strings and escapes.
pub fn match_brace(t: &str, open: usize) -> Option<usize> {
    let bytes = t.as_bytes();
    let mut depth = 0i32;
    let mut quote: u8 = 0;
    let mut i = open;
    while i < bytes.len() {
        let c = bytes[i];
        if quote != 0 {
            if c == b'\\' {
                i += 1;
            } else if c == quote {
                quote = 0;
            }
            i += 1;
            continue;
        }
        match c {
            b'"' | b'\'' => quote = c,
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// Line end after `from`, skipping spaces/tabs. Returns index after the newline,
/// or None if the rest of the line is not whitespace.
pub fn line_end_after(t: &str, from: usize) -> Option<usize> {
    let b = t.as_bytes();
    let mut i = from;
    while i < b.len() && (b[i] == b' ' || b[i] == b'\t') {
        i += 1;
    }
    if i == b.len() {
        return Some(i);
    }
    if b[i] == b'\n' {
        return Some(i + 1);
    }
    if b[i] == b'\r' && i + 1 < b.len() && b[i + 1] == b'\n' {
        return Some(i + 2);
    }
    None
}

fn header_re(block: &str) -> &'static Regex {
    // cache per block name via leak-free static list (few names only)
    use std::collections::HashMap;
    use std::sync::Mutex;
    static CACHE: OnceLock<Mutex<HashMap<String, &'static Regex>>> = OnceLock::new();
    let m = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut g = m.lock().unwrap();
    if let Some(r) = g.get(block) {
        return r;
    }
    let pat = format!(r"(?m)^[\t ]*{}(?![A-Za-z0-9_])[\t ]*\r?\n?[\t ]*\{{", regex::escape(block));
    let r: &'static Regex = Box::leak(Box::new(Regex::new(&pat).unwrap()));
    g.insert(block.to_string(), r);
    r
}

/// Empty a `Name { ... }` block in an .ao file (content replaced by nothing).
pub fn empty_block(text: &str, block: &str) -> (String, bool) {
    empty_block_unless(text, block, |_| false)
}

/// Empty a block unless `keep_if(body)` says keep.
pub fn empty_block_unless(text: &str, block: &str, keep_if: impl Fn(&str) -> bool) -> (String, bool) {
    let re = header_re(block);
    let Some(m) = re.find(text) else {
        return (text.to_string(), false);
    };
    let open = m.end() - 1; // the '{'
    let Some(close) = match_brace(text, open) else {
        return (text.to_string(), false);
    };
    let body = &text[open + 1..close];
    if body.chars().all(|c| c.is_whitespace()) {
        return (text.to_string(), false);
    }
    if keep_if(body) {
        return (text.to_string(), false);
    }
    let mut out = String::with_capacity(text.len());
    out.push_str(&text[..open + 1]);
    out.push_str(&text[close..]);
    (out, true)
}

/// Remove the whole `Name { ... }` block line(s) (for RemoveBlock).
pub fn remove_block(text: &str, block: &str) -> (String, bool) {
    let re = header_re(block);
    let Some(m) = re.find(text) else {
        return (text.to_string(), false);
    };
    let open = m.end() - 1;
    let Some(close) = match_brace(text, open) else {
        return (text.to_string(), false);
    };
    let mut end = line_end_after(text, close + 1).unwrap_or(text.len());
    if let Some(e2) = line_end_after(text, end) {
        if e2 > end {
            end = e2;
        }
    }
    let mut out = String::with_capacity(text.len());
    out.push_str(&text[..m.start()]);
    out.push_str(&text[end..]);
    (out, true)
}

// ---- JSON text helpers (for .env files) ----

fn json_key_re(key: &str) -> &'static Regex {
    use std::collections::HashMap;
    use std::sync::Mutex;
    static CACHE: OnceLock<Mutex<HashMap<String, &'static Regex>>> = OnceLock::new();
    let m = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut g = m.lock().unwrap();
    if let Some(r) = g.get(key) {
        return r;
    }
    let pat = format!(r#""{}"\s*:\s*\{{"#, regex::escape(key));
    let r: &'static Regex = Box::leak(Box::new(Regex::new(&pat).unwrap()));
    g.insert(key.to_string(), r);
    r
}

fn json_find(text: &str, key: &str) -> Option<(usize, usize)> {
    let re = json_key_re(key);
    let m = re.find(text)?;
    let open = m.end() - 1;
    let close = match_brace(text, open)?;
    Some((open, close))
}

fn has_content(text: &str, open: usize, close: usize) -> bool {
    text[open + 1..close].chars().any(|c| !c.is_whitespace())
}

pub fn json_empty_block(text: &str, key: &str) -> (String, bool) {
    let Some((open, close)) = json_find(text, key) else {
        return (text.to_string(), false);
    };
    if !has_content(text, open, close) {
        return (text.to_string(), false);
    }
    let mut out = String::with_capacity(text.len());
    out.push_str(&text[..open + 1]);
    out.push_str(&text[close..]);
    (out, true)
}

pub fn json_empty_block_if(text: &str, key: &str, gate_key: &str, pred: impl Fn(f64) -> bool) -> (String, bool) {
    let Some((open, close)) = json_find(text, key) else {
        return (text.to_string(), false);
    };
    let body = &text[open + 1..close];
    let pat = format!(r#""{}"\s*:\s*(-?\d+(?:\.\d+)?)"#, regex::escape(gate_key));
    let Ok(re) = Regex::new(&pat) else {
        return (text.to_string(), false);
    };
    let Some(c) = re.captures(body) else {
        return (text.to_string(), false);
    };
    let Ok(v) = c[1].parse::<f64>() else {
        return (text.to_string(), false);
    };
    if !pred(v) {
        return (text.to_string(), false);
    }
    let mut out = String::with_capacity(text.len());
    out.push_str(&text[..open + 1]);
    out.push_str(&text[close..]);
    (out, true)
}

// ---- HLSL helpers ----

fn shader_func_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?m)^[ \t]*(void|float[234]?)[ \t]+\w+[ \t]*\([^;{}]*\)\s*(?::\s*\w+)?\s*\{").unwrap()
    })
}

/// Find the matching `}` for `{` at `open`, HLSL-aware (skips // /* */ "...").
pub fn hlsl_match_brace(t: &str, open: usize) -> Option<usize> {
    let b = t.as_bytes();
    let n = b.len();
    let mut depth = 0i32;
    let mut i = open;
    while i < n {
        let c = b[i];
        if c == b'/' && i + 1 < n && b[i + 1] == b'/' {
            i += 2;
            while i < n && b[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if c == b'/' && i + 1 < n && b[i + 1] == b'*' {
            i += 2;
            while i + 1 < n && !(b[i] == b'*' && b[i + 1] == b'/') {
                i += 1;
            }
            i += 1;
            i += 1;
            continue;
        }
        if c == b'"' {
            i += 1;
            while i < n && b[i] != b'"' {
                if b[i] == b'\\' {
                    i += 1;
                }
                i += 1;
            }
            i += 1;
            continue;
        }
        if c == b'{' {
            depth += 1;
        } else if c == b'}' {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

/// Replace the body of a shader function `name(...) { ... }`.
pub fn replace_function_body(t: &str, func_name: &str, new_body: &str) -> (String, bool) {
    let pat = format!(r"{}\s*\(", regex::escape(func_name));
    let Ok(re) = Regex::new(&pat) else {
        return (t.to_string(), false);
    };
    let Some(m) = re.find(t) else {
        return (t.to_string(), false);
    };
    let Some(open_rel) = t[m.start()..].find('{') else {
        return (t.to_string(), false);
    };
    let open = m.start() + open_rel;
    let Some(close) = hlsl_match_brace(t, open) else {
        return (t.to_string(), false);
    };
    if t[open + 1..close].trim() == new_body.trim() {
        return (t.to_string(), false);
    }
    let mut out = String::with_capacity(t.len());
    out.push_str(&t[..open + 1]);
    out.push_str(new_body);
    out.push_str(&t[close..]);
    (out, true)
}

/// Zero every shader function body in a .hlsl file.
pub fn zero_shader_function_bodies(t: &str) -> (String, bool) {
    let re = shader_func_re();
    let mut out = String::with_capacity(t.len());
    let mut last = 0usize;
    let mut changed = false;
    for m in re.find_iter(t) {
        let open = m.end() - 1;
        if open < last {
            continue;
        }
        let Some(close) = hlsl_match_brace(t, open) else {
            continue;
        };
        let ret = &t[m.start()..m.end()];
        let ret_type = ret.split_whitespace().next().unwrap_or("");
        let stub = if ret_type == "void" {
            String::new()
        } else {
            format!("{ret_type} o = ({ret_type})0; return o;")
        };
        let body = &t[open + 1..close];
        out.push_str(&t[last..open + 1]);
        if body.trim() == stub.trim() {
            out.push_str(body);
        } else {
            if !stub.is_empty() {
                out.push(' ');
                out.push_str(&stub);
                out.push(' ');
            }
            changed = true;
        }
        last = close;
    }
    out.push_str(&t[last..]);
    if !changed {
        return (t.to_string(), false);
    }
    (out, true)
}

/// Empty `{{ ... }}` shader bodies in a .ffx file.
pub fn empty_ffx_shader_bodies(t: &str) -> (String, bool) {
    let b = t.as_bytes();
    let n = b.len();
    let mut out = String::with_capacity(t.len());
    let mut changed = false;
    let mut i = 0usize;
    while i < n {
        if b[i] == b'{' && i + 1 < n && b[i + 1] == b'{' {
            if let Some(close) = hlsl_match_brace(t, i) {
                if close > i + 1 {
                    let inner = &t[i + 2..close - 1];
                    let non_empty = inner.chars().any(|c| !c.is_whitespace());
                    out.push_str("{{}}");
                    if non_empty {
                        changed = true;
                    }
                    i = close + 1;
                    continue;
                }
            }
        }
        // push one char (careful with multibyte: copy a full char)
        let ch = t[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    if !changed {
        return (t.to_string(), false);
    }
    (out, true)
}

// ---- filters (global protect list + per-toggle rules) ----

pub struct Filter {
    exclude: Vec<Regex>,
    exclude_contains: Vec<String>,
    allow_only: Vec<String>,
}

impl Filter {
    pub fn new() -> Self {
        Self {
            exclude: Vec::new(),
            exclude_contains: Vec::new(),
            allow_only: Vec::new(),
        }
    }

    pub fn add_rule_lines(&mut self, lines: &[String]) {
        for line in lines {
            let mut t = line.trim();
            if t.is_empty() || t.starts_with('#') {
                continue;
            }
            if let Some(pos) = t.find(" #") {
                t = t[..pos].trim();
            }
            if t.is_empty() {
                continue;
            }
            let lower = t.to_lowercase();
            if lower.contains('*') || lower.contains('?') {
                let pat = glob_to_regex(&lower);
                if let Ok(r) = Regex::new(&pat) {
                    self.exclude.push(r);
                }
            } else {
                self.exclude_contains.push(lower);
            }
        }
    }

    pub fn allow_only(&mut self, frags: &[&str]) {
        for f in frags {
            let t = f.trim().to_lowercase();
            if !t.is_empty() {
                self.allow_only.push(t);
            }
        }
    }

    pub fn skip_edit(&self, path: &str) -> bool {
        let p = path.to_lowercase();
        if !self.allow_only.is_empty() && !self.allow_only.iter().any(|s| p.contains(s)) {
            return true;
        }
        if self.exclude.iter().any(|r| r.is_match(&p)) {
            return true;
        }
        self.exclude_contains.iter().any(|s| p.contains(s))
    }
}

fn glob_to_regex(glob: &str) -> String {
    let mut s = String::from("^");
    for c in glob.chars() {
        match c {
            '*' => s.push_str(".*"),
            '?' => s.push('.'),
            _ => s.push_str(&regex::escape(&c.to_string())),
        }
    }
    s.push('$');
    s
}

/// Load one of the bundled rules files (assets/rules/GgpXedit.rules.<name>).
pub fn rule_lines(name: &str) -> Vec<String> {
    let data = match name {
        "global.txt" => include_str!("../assets/rules/GgpXedit.rules.global.txt"),
        "nullaoparticles.txt" => include_str!("../assets/rules/GgpXedit.rules.nullaoparticles.txt"),
        "nulldarkness.txt" => include_str!("../assets/rules/GgpXedit.rules.nulldarkness.txt"),
        "nulleffectpackages.txt" => include_str!("../assets/rules/GgpXedit.rules.nulleffectpackages.txt"),
        "nulleffects.txt" => include_str!("../assets/rules/GgpXedit.rules.nulleffects.txt"),
        "nullenvironment.txt" => include_str!("../assets/rules/GgpXedit.rules.nullenvironment.txt"),
        "nullenvironmentfx.txt" => include_str!("../assets/rules/GgpXedit.rules.nullenvironmentfx.txt"),
        "nullenvironmentsounds.txt" => include_str!("../assets/rules/GgpXedit.rules.nullenvironmentsounds.txt"),
        "nullitemmodels.txt" => include_str!("../assets/rules/GgpXedit.rules.nullitemmodels.txt"),
        "nullmtx.txt" => include_str!("../assets/rules/GgpXedit.rules.nullmtx.txt"),
        "nullsound.txt" => include_str!("../assets/rules/GgpXedit.rules.nullsound.txt"),
        "nullwakepetsx.txt" => include_str!("../assets/rules/GgpXedit.rules.nullwakepetsx.txt"),
        "silentmonsters.txt" => include_str!("../assets/rules/GgpXedit.rules.silentmonsters.txt"),
        "silentworld.txt" => include_str!("../assets/rules/GgpXedit.rules.silentworld.txt"),
        _ => "",
    };
    data.lines().map(|l| l.to_string()).collect()
}
