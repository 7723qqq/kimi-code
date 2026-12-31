use std::collections::{HashMap, HashSet};

const MAX_STACKS: usize = 256;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CharRange {
    pub start: u32,
    pub end: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CharClass {
    pub negated: bool,
    pub ranges: Vec<CharRange>,
}

impl CharClass {
    pub fn matches(&self, ch: u32) -> bool {
        let inside = self.ranges.iter().any(|r| ch >= r.start && ch <= r.end);
        if self.negated { !inside } else { inside }
    }

    pub fn any() -> Self {
        Self {
            negated: false,
            ranges: vec![CharRange {
                start: 0,
                end: 0x10_FFFF,
            }],
        }
    }

    fn ascii_mask(&self) -> (u128, bool) {
        let mut mask = 0u128;
        for c in 0u32..128 {
            if self.matches(c) {
                mask |= 1u128 << c;
            }
        }
        let non_ascii = if self.negated {
            self.ranges.iter().all(|r| r.end < 0x10_FFFF)
                && !self
                    .ranges
                    .iter()
                    .any(|r| r.start <= 0x80 && r.end >= 0x10_FFFF)
        } else {
            self.ranges.iter().any(|r| r.end >= 0x80)
        };
        (mask, non_ascii)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Sym {
    Char(u32),
    Class(CharClass),
    Rule(usize),
}

#[derive(Clone, Debug)]
struct RuleDef {
    alts: Vec<Vec<Sym>>,
}

#[derive(Clone, Debug)]
pub struct Grammar {
    rules: Vec<RuleDef>,
    root_id: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Frame {
    rule: u32,
    alt: u16,
    sym: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Stack {
    frames: Vec<Frame>,
}

#[derive(Clone, Debug)]
pub struct GrammarState<'g> {
    grammar: &'g Grammar,
    stacks: Vec<Stack>,
    pending_utf8: [u8; 4],
    pending_len: u8,
}

impl Grammar {
    pub fn parse(src: &str, root_name: &str) -> Result<Self, String> {
        let mut parser = Parser::new(src);
        parser.parse_all()?;
        let root_id = *parser
            .rule_ids
            .get(root_name)
            .ok_or_else(|| format!("GBNF root rule '{root_name}' not found"))?;
        for (idx, r) in parser.rules.iter().enumerate() {
            if r.alts.is_empty() {
                let name = parser
                    .rule_ids
                    .iter()
                    .find_map(|(k, &v)| if v == idx { Some(k.as_str()) } else { None })
                    .unwrap_or("?");
                return Err(format!("GBNF rule '{name}' was referenced but not defined"));
            }
        }
        Ok(Self {
            rules: parser.rules,
            root_id,
        })
    }

    pub fn initial_state(&self) -> GrammarState<'_> {
        let initial = Stack {
            frames: vec![Frame {
                rule: self.root_id as u32,
                alt: 0,
                sym: 0,
            }],
        };
        let mut expanded = Vec::new();
        let mut seed_stacks = Vec::new();
        for (alt_idx, alt) in self.rules[self.root_id].alts.iter().enumerate() {
            if alt.is_empty() {
                seed_stacks.push(Stack { frames: Vec::new() });
            } else {
                seed_stacks.push(Stack {
                    frames: vec![Frame {
                        rule: self.root_id as u32,
                        alt: alt_idx as u16,
                        sym: 0,
                    }],
                });
            }
        }
        let _ = initial;
        expand_stacks(self, seed_stacks, &mut expanded);
        GrammarState {
            grammar: self,
            stacks: expanded,
            pending_utf8: [0; 4],
            pending_len: 0,
        }
    }
}

fn expand_stacks(grammar: &Grammar, queue_in: Vec<Stack>, out: &mut Vec<Stack>) {
    let mut work = queue_in;
    let mut seen_work: HashSet<Stack> = work.iter().cloned().collect();
    let mut seen_out: HashSet<Stack> = HashSet::new();

    while let Some(mut stack) = work.pop() {
        if out.len() >= MAX_STACKS {
            break;
        }
        if stack.frames.is_empty() {
            if seen_out.insert(stack.clone()) {
                out.push(stack);
            }
            continue;
        }
        let top = *stack.frames.last().unwrap();
        let rule = &grammar.rules[top.rule as usize];
        let alt = &rule.alts[top.alt as usize];
        if (top.sym as usize) >= alt.len() {
            stack.frames.pop();
            if seen_work.insert(stack.clone()) {
                work.push(stack);
            }
            continue;
        }
        match &alt[top.sym as usize] {
            Sym::Char(_) | Sym::Class(_) => {
                if seen_out.insert(stack.clone()) {
                    out.push(stack);
                }
            }
            Sym::Rule(target_id) => {
                let mut base = stack;
                let parent = base.frames.last().unwrap();
                let next_sym = parent.sym + 1;
                if (next_sym as usize) >= grammar.rules[parent.rule as usize].alts[parent.alt as usize].len() {
                    base.frames.pop();
                } else {
                    base.frames.last_mut().unwrap().sym = next_sym;
                }
                let target = &grammar.rules[*target_id];
                for (alt_idx, t_alt) in target.alts.iter().enumerate() {
                    let mut next = base.clone();
                    if !t_alt.is_empty() {
                        next.frames.push(Frame {
                            rule: *target_id as u32,
                            alt: alt_idx as u16,
                            sym: 0,
                        });
                    }
                    if next.frames.len() <= 128 && seen_work.insert(next.clone()) {
                        work.push(next);
                    }
                }
            }
        }
    }
}

fn expected_utf8_len(lead: u8) -> u8 {
    match lead {
        0x00..=0x7F => 1,
        0xC2..=0xDF => 2,
        0xE0..=0xEF => 3,
        0xF0..=0xF4 => 4,
        _ => 0,
    }
}

fn decode_utf8_seq(buf: &[u8]) -> Option<u32> {
    std::str::from_utf8(buf).ok()?.chars().next().map(|c| c as u32)
}

impl<'g> GrammarState<'g> {
    pub fn accepts_eos(&self) -> bool {
        self.pending_len == 0 && self.stacks.iter().any(|s| s.frames.is_empty())
    }

    pub fn is_dead(&self) -> bool {
        self.stacks.is_empty()
    }

    pub fn allowed_first_byte_filter(&self) -> (u128, bool) {
        if self.pending_len > 0 {
            return (0, true);
        }
        let mut mask = 0u128;
        let mut non_ascii = false;
        for s in &self.stacks {
            let Some(top) = s.frames.last() else {
                continue;
            };
            let alt = &self.grammar.rules[top.rule as usize].alts[top.alt as usize];
            let Some(sym) = alt.get(top.sym as usize) else {
                continue;
            };
            match sym {
                Sym::Char(c) => {
                    if *c < 128 {
                        mask |= 1u128 << *c;
                    } else {
                        non_ascii = true;
                    }
                }
                Sym::Class(cc) => {
                    let (cm, cn) = cc.ascii_mask();
                    mask |= cm;
                    non_ascii |= cn;
                }
                Sym::Rule(_) => {
                    mask = u128::MAX;
                    non_ascii = true;
                }
            }
        }
        (mask, non_ascii)
    }

    fn step_codepoint(&self, cp: u32) -> Vec<Stack> {
        let mut next_raw = Vec::new();
        for s in &self.stacks {
            let Some(top) = s.frames.last() else {
                continue;
            };
            let alt = &self.grammar.rules[top.rule as usize].alts[top.alt as usize];
            let Some(sym) = alt.get(top.sym as usize) else {
                continue;
            };
            let matched = match sym {
                Sym::Char(c) => *c == cp,
                Sym::Class(cc) => cc.matches(cp),
                Sym::Rule(_) => false,
            };
            if matched {
                let mut cloned = s.clone();
                cloned.frames.last_mut().unwrap().sym += 1;
                next_raw.push(cloned);
            }
        }
        if next_raw.is_empty() {
            return Vec::new();
        }
        let mut expanded = Vec::new();
        expand_stacks(self.grammar, next_raw, &mut expanded);
        expanded
    }

    pub fn try_step_bytes(&self, bytes: &[u8]) -> Option<GrammarState<'g>> {
        if bytes.is_empty() {
            return Some(self.clone());
        }
        let mut state = self.clone();
        for &b in bytes {
            if state.pending_len == 0 {
                let need = expected_utf8_len(b);
                if need == 0 {
                    return None;
                }
                if need == 1 {
                    let next_stacks = state.step_codepoint(b as u32);
                    if next_stacks.is_empty() {
                        return None;
                    }
                    state.stacks = next_stacks;
                } else {
                    if !state.can_accept_utf8_lead(b, need) {
                        return None;
                    }
                    state.pending_utf8[0] = b;
                    state.pending_len = 1;
                }
            } else {
                if !(0x80..=0xBF).contains(&b) {
                    return None;
                }
                let lead = state.pending_utf8[0];
                let need = expected_utf8_len(lead);
                if need == 0 || (state.pending_len as usize) >= 4 {
                    return None;
                }
                state.pending_utf8[state.pending_len as usize] = b;
                state.pending_len += 1;
                if state.pending_len == need {
                    let cp = decode_utf8_seq(&state.pending_utf8[..need as usize])?;
                    state.pending_len = 0;
                    let next_stacks = state.step_codepoint(cp);
                    if next_stacks.is_empty() {
                        return None;
                    }
                    state.stacks = next_stacks;
                }
            }
        }
        if state.stacks.is_empty() {
            None
        } else {
            Some(state)
        }
    }

    fn can_accept_utf8_lead(&self, _lead: u8, _need: u8) -> bool {
        let (_, non_ascii) = self.allowed_first_byte_filter();
        non_ascii
    }

    pub fn token_allowed(
        &self,
        tok_id: i32,
        eos_id: i32,
        token_bytes: &[Vec<u8>],
    ) -> bool {
        if tok_id == eos_id {
            return self.accepts_eos();
        }
        let Some(bytes) = token_bytes.get(tok_id.max(0) as usize) else {
            return false;
        };
        if bytes.is_empty() {
            return false;
        }
        self.try_step_bytes(bytes).is_some()
    }

    pub fn pick_best_valid_greedy(
        &self,
        logits: &[f32],
        eos_id: i32,
        token_bytes: &[Vec<u8>],
    ) -> Option<i32> {
        let (ascii_mask, non_ascii) = self.allowed_first_byte_filter();
        let can_eos = self.accepts_eos();
        let mut best_id: i32 = -1;
        let mut best_val = f32::NEG_INFINITY;
        for (id, &val) in logits.iter().enumerate() {
            if val <= best_val || !val.is_finite() {
                continue;
            }
            let id_i = id as i32;
            if id_i == eos_id {
                if can_eos {
                    best_val = val;
                    best_id = id_i;
                }
                continue;
            }
            let Some(bytes) = token_bytes.get(id) else {
                continue;
            };
            let Some(&first) = bytes.first() else {
                continue;
            };
            if first < 128 {
                if (ascii_mask & (1u128 << first)) == 0 {
                    continue;
                }
            } else if !non_ascii {
                continue;
            }
            if self.try_step_bytes(bytes).is_some() {
                best_val = val;
                best_id = id_i;
            }
        }
        if best_id >= 0 { Some(best_id) } else { None }
    }

    pub fn filter_candidates(
        &self,
        candidates: &[(i32, f32)],
        eos_id: i32,
        token_bytes: &[Vec<u8>],
    ) -> Vec<(i32, f32)> {
        candidates
            .iter()
            .copied()
            .filter(|&(id, _)| self.token_allowed(id, eos_id, token_bytes))
            .collect()
    }
}

struct Parser<'a> {
    src: &'a str,
    pos: usize,
    rules: Vec<RuleDef>,
    rule_ids: HashMap<String, usize>,
    anon_seq: usize,
}

impl<'a> Parser<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            src,
            pos: 0,
            rules: Vec::new(),
            rule_ids: HashMap::new(),
            anon_seq: 0,
        }
    }

    fn peek(&self) -> Option<char> {
        self.src[self.pos..].chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let ch = self.peek()?;
        self.pos += ch.len_utf8();
        Some(ch)
    }

    fn skip_ws_and_comments(&mut self, allow_newline: bool) {
        loop {
            while let Some(c) = self.peek() {
                if c == ' ' || c == '\t' || c == '\r' || (allow_newline && c == '\n') {
                    self.bump();
                } else {
                    break;
                }
            }
            if self.peek() == Some('#') {
                while let Some(c) = self.bump() {
                    if c == '\n' {
                        if !allow_newline {
                            self.pos -= 1;
                        }
                        break;
                    }
                }
                continue;
            }
            break;
        }
    }

    fn starts_with(&self, s: &str) -> bool {
        self.src[self.pos..].starts_with(s)
    }

    fn intern_rule(&mut self, name: &str) -> usize {
        if let Some(&id) = self.rule_ids.get(name) {
            id
        } else {
            let id = self.rules.len();
            self.rules.push(RuleDef { alts: Vec::new() });
            self.rule_ids.insert(name.to_string(), id);
            id
        }
    }

    fn fresh_rule(&mut self, alts: Vec<Vec<Sym>>) -> usize {
        self.anon_seq += 1;
        let name = format!("__anon_{}", self.anon_seq);
        let id = self.rules.len();
        self.rules.push(RuleDef { alts });
        self.rule_ids.insert(name, id);
        id
    }

    fn parse_ident(&mut self) -> Result<String, String> {
        let start = self.pos;
        while let Some(c) = self.peek() {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                self.bump();
            } else {
                break;
            }
        }
        if self.pos == start {
            return Err(format!("Expected GBNF identifier at offset {}", self.pos));
        }
        Ok(self.src[start..self.pos].to_string())
    }

    fn parse_all(&mut self) -> Result<(), String> {
        loop {
            self.skip_ws_and_comments(true);
            if self.pos >= self.src.len() {
                break;
            }
            let name = self.parse_ident()?;
            self.skip_ws_and_comments(false);
            if !self.starts_with("::=") {
                return Err(format!("Expected '::=' after rule '{name}' at offset {}", self.pos));
            }
            self.pos += 3;
            let rule_id = self.intern_rule(&name);
            let alts = self.parse_alternation(false)?;
            if !self.rules[rule_id].alts.is_empty() {
                return Err(format!("Duplicate GBNF rule '{name}'"));
            }
            self.rules[rule_id].alts = alts;
        }
        Ok(())
    }

    fn parse_alternation(&mut self, inside_paren: bool) -> Result<Vec<Vec<Sym>>, String> {
        let mut alts = Vec::new();
        loop {
            self.skip_ws_and_comments(inside_paren);
            let seq = self.parse_sequence(inside_paren)?;
            alts.push(seq);
            self.skip_ws_and_comments(inside_paren);
            if self.peek() == Some('|') {
                self.bump();
                continue;
            }
            break;
        }
        Ok(alts)
    }

    fn lookahead_is_rule_start(&self) -> bool {
        let mut i = self.pos;
        let bytes = self.src.as_bytes();
        let start = i;
        while i < bytes.len()
            && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'-' || bytes[i] == b'_')
        {
            i += 1;
        }
        if i == start {
            return false;
        }
        while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
            i += 1;
        }
        self.src[i..].starts_with("::=")
    }

    fn parse_sequence(&mut self, inside_paren: bool) -> Result<Vec<Sym>, String> {
        let mut seq = Vec::new();
        loop {
            self.skip_ws_and_comments(inside_paren);
            let Some(c) = self.peek() else {
                break;
            };
            if c == '|' || (inside_paren && c == ')') {
                break;
            }
            if !inside_paren && c == '\n' {
                let saved = self.pos;
                self.skip_ws_and_comments(true);
                if self.pos >= self.src.len()
                    || self.lookahead_is_rule_start()
                    || self.peek() == Some('|')
                {
                    if self.peek() != Some('|') {
                        self.pos = saved;
                    }
                    break;
                }
            }
            let atom_syms = self.parse_atom()?;
            let mut applied = atom_syms;
            if let Some(q) = self.peek() {
                if q == '?' || q == '*' || q == '+' {
                    self.bump();
                    applied = vec![self.wrap_quantifier(applied, q)];
                } else if q == '{' {
                    if let Some((min_rep, max_rep)) = self.try_parse_brace_quantifier() {
                        applied = self.wrap_range_quantifier(applied, min_rep, max_rep);
                    }
                }
            }
            seq.extend(applied);
        }
        Ok(seq)
    }

    fn wrap_quantifier(&mut self, syms: Vec<Sym>, q: char) -> Sym {
        match q {
            '?' => {
                let id = self.fresh_rule(vec![syms, Vec::new()]);
                Sym::Rule(id)
            }
            '*' => {
                let id = self.fresh_rule(Vec::new());
                let mut rec = syms;
                rec.push(Sym::Rule(id));
                self.rules[id].alts = vec![rec, Vec::new()];
                Sym::Rule(id)
            }
            '+' => {
                let id = self.fresh_rule(Vec::new());
                let mut rec = syms.clone();
                rec.push(Sym::Rule(id));
                self.rules[id].alts = vec![rec, syms];
                Sym::Rule(id)
            }
            _ => unreachable!(),
        }
    }

    fn wrap_range_quantifier(
        &mut self,
        syms: Vec<Sym>,
        min_rep: usize,
        max_rep: Option<usize>,
    ) -> Vec<Sym> {
        let mut out = Vec::new();
        for _ in 0..min_rep {
            out.extend(syms.clone());
        }
        match max_rep {
            Some(max_r) => {
                let extra = max_r.saturating_sub(min_rep);
                for _ in 0..extra {
                    out.push(self.wrap_quantifier(syms.clone(), '?'));
                }
            }
            None => {
                out.push(self.wrap_quantifier(syms, '*'));
            }
        }
        out
    }

    fn try_parse_brace_quantifier(&mut self) -> Option<(usize, Option<usize>)> {
        let saved = self.pos;
        self.bump();
        let min_s = self.take_digits();
        if min_s.is_empty() {
            self.pos = saved;
            return None;
        }
        let min_rep = min_s.parse::<usize>().ok()?;
        let max_rep = if self.peek() == Some(',') {
            self.bump();
            let max_s = self.take_digits();
            if max_s.is_empty() {
                None
            } else {
                Some(max_s.parse::<usize>().ok()?)
            }
        } else {
            Some(min_rep)
        };
        if self.peek() == Some('}') {
            self.bump();
            if let Some(mx) = max_rep
                && mx < min_rep
            {
                self.pos = saved;
                return None;
            }
            Some((min_rep, max_rep))
        } else {
            self.pos = saved;
            None
        }
    }

    fn take_digits(&mut self) -> String {
        let start = self.pos;
        while let Some(c) = self.peek() {
            if c.is_ascii_digit() {
                self.bump();
            } else {
                break;
            }
        }
        self.src[start..self.pos].to_string()
    }

    fn parse_atom(&mut self) -> Result<Vec<Sym>, String> {
        let Some(c) = self.peek() else {
            return Err("Unexpected end of GBNF input".into());
        };
        match c {
            '"' => self.parse_string(),
            '[' => Ok(vec![Sym::Class(self.parse_char_class()?)]),
            '.' => {
                self.bump();
                Ok(vec![Sym::Class(CharClass::any())])
            }
            '(' => {
                self.bump();
                let alts = self.parse_alternation(true)?;
                self.skip_ws_and_comments(true);
                if self.bump() != Some(')') {
                    return Err(format!("Expected ')' at offset {}", self.pos));
                }
                let id = self.fresh_rule(alts);
                Ok(vec![Sym::Rule(id)])
            }
            _ => {
                let name = self.parse_ident()?;
                let id = self.intern_rule(&name);
                Ok(vec![Sym::Rule(id)])
            }
        }
    }

    fn parse_escape(&mut self) -> Result<u32, String> {
        let Some(c) = self.bump() else {
            return Err("Unterminated escape in GBNF".into());
        };
        let cp = match c {
            'n' => b'\n' as u32,
            'r' => b'\r' as u32,
            't' => b'\t' as u32,
            'b' => 0x08,
            'f' => 0x0C,
            '\\' => b'\\' as u32,
            '"' => b'"' as u32,
            '\'' => b'\'' as u32,
            '/' => b'/' as u32,
            ']' => b']' as u32,
            '-' => b'-' as u32,
            'x' => self.parse_hex(2)?,
            'u' => self.parse_hex(4)?,
            'U' => self.parse_hex(8)?,
            other => other as u32,
        };
        Ok(cp)
    }

    fn parse_hex(&mut self, count: usize) -> Result<u32, String> {
        let mut val = 0u32;
        for _ in 0..count {
            let Some(c) = self.bump() else {
                return Err("Truncated hex escape in GBNF".into());
            };
            let digit = c
                .to_digit(16)
                .ok_or_else(|| format!("Invalid hex escape char '{c}' in GBNF"))?;
            val = (val << 4) | digit;
        }
        Ok(val)
    }

    fn parse_string(&mut self) -> Result<Vec<Sym>, String> {
        self.bump();
        let mut syms = Vec::new();
        while let Some(c) = self.bump() {
            match c {
                '"' => return Ok(syms),
                '\\' => syms.push(Sym::Char(self.parse_escape()?)),
                other => syms.push(Sym::Char(other as u32)),
            }
        }
        Err("Unterminated string literal in GBNF".into())
    }

    fn parse_char_class(&mut self) -> Result<CharClass, String> {
        self.bump();
        let negated = if self.peek() == Some('^') {
            self.bump();
            true
        } else {
            false
        };
        let mut ranges = Vec::new();
        let mut first = true;
        while let Some(c) = self.peek() {
            if c == ']' && !first {
                self.bump();
                return Ok(CharClass { negated, ranges });
            }
            first = false;
            let start = if c == '\\' {
                self.bump();
                self.parse_escape()?
            } else {
                self.bump().unwrap() as u32
            };
            if self.peek() == Some('-') {
                let saved = self.pos;
                self.bump();
                if self.peek() == Some(']') {
                    self.pos = saved;
                    ranges.push(CharRange { start, end: start });
                } else {
                    let end = if self.peek() == Some('\\') {
                        self.bump();
                        self.parse_escape()?
                    } else {
                        self.bump()
                            .ok_or("Unterminated char class range in GBNF")? as u32
                    };
                    ranges.push(CharRange {
                        start: start.min(end),
                        end: start.max(end),
                    });
                }
            } else {
                ranges.push(CharRange { start, end: start });
            }
        }
        Err("Unterminated character class in GBNF".into())
    }
}

#[cfg(test)]
mod tests {
    use super::Grammar;

    #[test]
    fn parses_json_schema_gbnf_with_optionals_unions_and_cjk() {
        let gbnf = r#"
root ::= obj-1
obj-1 ::= "{" ws "\"kind\"" ws ":" ws const-2 (ws "," ws "\"tag\"" ws ":" ws type-3)? (ws "," ws "\"extra\"" ws ":" ws union-4)? ws "}"
const-2 ::= ("\"note\"")
type-3 ::= (string | null)
union-4 ::= (integer | boolean)
ws ::= [ \t\n\r]*
string ::= "\"" ([^"\\] | "\\" (["\\/bfnrt] | "u" [0-9a-fA-F]{4}))* "\""
boolean ::= "true" | "false"
null ::= "null"
integer ::= "-"? ([0-9] | [1-9] [0-9]*)
"#;
        let grammar = Grammar::parse(gbnf, "root").unwrap();
        for valid in [
            r#"{"kind":"note"}"#,
            r#"{"kind": "note", "tag": "中文标签\nOK"}"#,
            r#"{"kind":"note","tag":null,"extra":42}"#,
            r#"{"kind":"note","extra":true}"#,
        ] {
            let st = grammar.initial_state().try_step_bytes(valid.as_bytes());
            assert!(st.as_ref().is_some_and(|s| s.accepts_eos()), "should accept {valid}");
        }
        for invalid in [
            r#"{"kind":"other"}"#,
            r#"{"kind":"note","tag":123}"#,
            r#"{"kind":"note","extra":"bad"}"#,
            r#"{"kind":"note""#,
        ] {
            let st = grammar.initial_state().try_step_bytes(invalid.as_bytes());
            assert!(st.as_ref().is_none_or(|s| !s.accepts_eos()), "should reject {invalid}");
        }
    }

    #[test]
    fn supports_utf8_split_across_token_boundaries() {
        let g = Grammar::parse(r#"root ::= "\"" [^"\\]+ "\"""#, "root").unwrap();
        let bytes = "\"中文测试\"".as_bytes();
        let mut st = g.initial_state();
        for &b in bytes {
            st = st.try_step_bytes(&[b]).expect("single byte step should succeed");
        }
        assert!(st.accepts_eos());
    }

    #[test]
    fn picks_best_valid_greedy_token_and_allows_eos_when_accepting() {
        let g = Grammar::parse(r#"root ::= "ok" | "no""#, "root").unwrap();
        let vocab = vec![
            b"bad".to_vec(),
            b"<eos>".to_vec(),
            b"ok".to_vec(),
            b"no".to_vec(),
        ];
        let st = g.initial_state();
        let logits = [99.0f32, 50.0, 2.0, 5.0];
        assert_eq!(st.pick_best_valid_greedy(&logits, 1, &vocab), Some(3));
        let after = st.try_step_bytes(&vocab[3]).unwrap();
        assert!(after.accepts_eos());
        let logits2 = [99.0f32, 1.0, 10.0, 10.0];
        assert_eq!(after.pick_best_valid_greedy(&logits2, 1, &vocab), Some(1));
    }

    #[test]
    fn rejects_missing_or_undefined_root() {
        assert!(Grammar::parse("a ::= \"x\"", "root").is_err());
        assert!(Grammar::parse("root ::= missing", "root").is_err());
    }

    #[test]
    fn long_json_string_does_not_hit_stack_depth_limit() {
        let g = Grammar::parse(
            r#"root ::= "{\"rationale\":" string "}"
string ::= "\"" ([^"\\] | "\\" (["\\/bfnrt] | "u" [0-9a-fA-F]{4}))* "\""
"#,
            "root",
        )
        .unwrap();
        let long_text = "a".repeat(600);
        let payload = format!(r#"{{"rationale":"{long_text}"}}"#);
        let st = g
            .initial_state()
            .try_step_bytes(payload.as_bytes())
            .expect("600-char JSON string must remain valid");
        assert!(st.accepts_eos());
    }
}
