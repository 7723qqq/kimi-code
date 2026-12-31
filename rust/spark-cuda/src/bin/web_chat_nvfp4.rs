use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Instant;

use serde_json::{Value, json};
use spark_cuda::dspark::{BLOCK_SIZE, DSparkDraftEngine};
use spark_cuda::model::{MAX_PREFILL_M, NvMode, SparkTargetEngine};
use tokenizers::Tokenizer;

const SYS_HDR: &str =
    "<｜start▁of▁sentence｜><|System|>\nyou are a helpful assistant.<｜end▁of▁sentence｜>";

const INDEX_HTML: &str = r##"<!doctype html>
<html lang="zh-CN">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Spark NVFP4 实时对话</title>
<style>
  :root {
    --bg: #0f1115;
    --panel: #161920;
    --border: #262b36;
    --text: #e6e9ef;
    --muted: #8b94a7;
    --user: #1f2a44;
    --bot: #181c24;
    --accent: #4c8dff;
    --ok: #34d399;
    --warn: #fbbf24;
    --err: #f87171;
  }
  * { box-sizing: border-box; }
  body {
    margin: 0; height: 100vh; display: flex; flex-direction: column;
    background: var(--bg); color: var(--text);
    font: 14px/1.6 -apple-system, BlinkMacSystemFont, "Segoe UI", "PingFang SC", "Microsoft YaHei", sans-serif;
  }
  header {
    padding: 12px 20px; border-bottom: 1px solid var(--border); background: var(--panel);
    display: flex; align-items: center; justify-content: space-between; gap: 12px; flex-wrap: wrap;
  }
  .title-wrap { display: flex; flex-direction: column; gap: 2px; min-width: 0; }
  .title { font-weight: 600; font-size: 15px; display: flex; align-items: center; gap: 8px; }
  .badge {
    font-size: 11px; padding: 2px 8px; border-radius: 999px;
    background: rgba(52, 211, 153, .14); color: var(--ok); border: 1px solid rgba(52, 211, 153, .35);
    font-weight: 500;
  }
  .sub { font-size: 12px; color: var(--muted); font-family: ui-monospace, SFMono-Regular, Consolas, monospace; }
  .actions { display: flex; align-items: center; gap: 10px; }
  select, button, input[type="number"] {
    background: var(--bg); color: var(--text); border: 1px solid var(--border);
    border-radius: 8px; padding: 6px 10px; font-size: 13px;
  }
  button { cursor: pointer; font-weight: 500; transition: .15s; }
  button:hover:not(:disabled) { border-color: var(--accent); }
  button:disabled { opacity: .5; cursor: not-allowed; }
  button.primary { background: var(--accent); border-color: var(--accent); color: #fff; }
  button.danger { border-color: rgba(248,113,113,.4); color: var(--err); }
  main {
    flex: 1; overflow-y: auto; padding: 20px;
    display: flex; flex-direction: column; gap: 14px;
    max-width: 960px; width: 100%; margin: 0 auto;
  }
  .empty {
    margin: auto; text-align: center; color: var(--muted); max-width: 520px;
    padding: 32px; border: 1px dashed var(--border); border-radius: 14px;
  }
  .empty h2 { margin: 0 0 8px; color: var(--text); font-size: 17px; }
  .chips { display: flex; gap: 8px; flex-wrap: wrap; justify-content: center; margin-top: 14px; }
  .chip {
    background: var(--panel); border: 1px solid var(--border); color: var(--text);
    padding: 6px 11px; border-radius: 999px; font-size: 12px; cursor: pointer;
  }
  .chip:hover { border-color: var(--accent); }
  .msg { display: flex; flex-direction: column; gap: 4px; max-width: 88%; }
  .msg.user { align-self: flex-end; align-items: flex-end; }
  .msg.bot { align-self: flex-start; align-items: flex-start; }
  .bubble {
    padding: 10px 14px; border-radius: 12px; white-space: pre-wrap; word-break: break-word;
    border: 1px solid var(--border);
  }
  .msg.user .bubble { background: var(--user); border-color: rgba(76,141,255,.35); }
  .msg.bot .bubble { background: var(--bot); font-family: inherit; }
  details.think {
    margin-bottom: 6px; border: 1px solid var(--border); border-radius: 10px;
    background: rgba(76,141,255,.06); padding: 6px 10px; font-size: 12.5px; color: var(--muted);
    max-width: 100%;
  }
  details.think summary { cursor: pointer; user-select: none; color: #9db7e5; font-weight: 500; }
  details.think .think-body { margin-top: 6px; white-space: pre-wrap; word-break: break-word; }
  .meta {
    font-size: 11px; color: var(--muted);
    font-family: ui-monospace, SFMono-Regular, Consolas, monospace;
  }
  footer {
    border-top: 1px solid var(--border); background: var(--panel); padding: 12px 20px;
  }
  .composer {
    max-width: 960px; margin: 0 auto; display: flex; gap: 10px; align-items: flex-end;
  }
  textarea {
    flex: 1; resize: none; min-height: 44px; max-height: 160px; padding: 10px 12px;
    border-radius: 10px; border: 1px solid var(--border); background: var(--bg); color: var(--text);
    font: inherit; outline: none;
  }
  textarea:focus { border-color: var(--accent); }
  .hint {
    max-width: 960px; margin: 6px auto 0; font-size: 11px; color: var(--muted);
    display: flex; justify-content: space-between;
  }
  .cursor::after { content: "▍"; color: var(--accent); animation: blink 1s steps(1) infinite; }
  @keyframes blink { 50% { opacity: 0; } }
</style>
</head>
<body>
<header>
  <div class="title-wrap">
    <div class="title">Spark-X2.6-4B 本地对话 <span id="modeBadge" class="badge">加载中…</span></div>
    <div id="statusLine" class="sub">正在连接本地推理引擎…</div>
  </div>
  <div class="actions">
    <label class="sub" style="display:flex;align-items:center;gap:4px;cursor:pointer"><input id="thinkToggle" type="checkbox" checked> 思考</label>
    <label class="sub">温度 <input id="tempInput" type="number" min="0" max="2" step="0.05" value="0.6" style="width:58px"></label>
    <label class="sub">重复惩罚 <input id="repInput" type="number" min="1" max="2" step="0.01" value="1.0" style="width:60px"></label>
    <label class="sub">频率惩罚 <input id="freqInput" type="number" min="0" max="2" step="0.05" value="0.0" style="width:58px"></label>
    <label class="sub">最大输出 <input id="maxTokens" type="number" min="16" max="10240" step="32" value="10240" style="width:82px"></label>
    <button id="stopBtn" class="danger" disabled>停止</button>
    <button id="resetBtn">新对话</button>
  </div>
</header>

<main id="chat">
  <div id="emptyState" class="empty">
    <h2>开始实时对话</h2>
    <div>直接与本地 GPU 上的 Spark-X2.6-4B + DSpark 投机解码模型流式对话，保留真实多轮 KV Cache。</div>
    <div class="chips">
      <button class="chip" data-q="用简短的中文解释什么是 NVFP4 和它为什么比 FP16 省显存。">解释 NVFP4</button>
      <button class="chip" data-q="小明有 3 个苹果，给了小红 1 个，又买了一袋 5 个装的，路上吃掉 2 个。他现在比最初多了几个？请逐步计算。">苹果逻辑题</button>
      <button class="chip" data-q="写一个简洁的 Rust 函数 fast_gcd(a: u64, b: u64) -> u64，并附 2 个单元测试。">Rust 代码</button>
      <button class="chip" data-q='请严格只输出一个合法 JSON 对象，字段：language、is_compiled、year、features(3个)，描述 Rust。'>严格 JSON</button>
    </div>
  </div>
</main>

<footer>
  <div class="composer">
    <textarea id="input" rows="1" placeholder="输入消息… (Enter 发送，Shift+Enter 换行)"></textarea>
    <button id="sendBtn" class="primary">发送</button>
  </div>
  <div class="hint">
    <span id="ctxInfo">KV 上下文: 0 / 163840</span>
    <span>OpenAI API: http://127.0.0.1:8787/v1</span>
  </div>
</footer>

<script>
const chat = document.getElementById('chat');
const emptyState = document.getElementById('emptyState');
const input = document.getElementById('input');
const sendBtn = document.getElementById('sendBtn');
const stopBtn = document.getElementById('stopBtn');
const resetBtn = document.getElementById('resetBtn');
const maxTokensEl = document.getElementById('maxTokens');
const tempEl = document.getElementById('tempInput');
const repEl = document.getElementById('repInput');
const freqEl = document.getElementById('freqInput');
const thinkToggle = document.getElementById('thinkToggle');
const modeBadge = document.getElementById('modeBadge');
const statusLine = document.getElementById('statusLine');
const ctxInfo = document.getElementById('ctxInfo');

let controller = null;

function setBusy(busy) {
  sendBtn.disabled = busy;
  resetBtn.disabled = busy;
  stopBtn.disabled = !busy;
}

function appendMsg(role, text) {
  if (emptyState) emptyState.style.display = 'none';
  const wrap = document.createElement('div');
  wrap.className = 'msg ' + role;
  const think = document.createElement('details');
  think.className = 'think';
  think.open = true;
  think.style.display = 'none';
  const summary = document.createElement('summary');
  summary.textContent = '思考过程';
  const thinkBody = document.createElement('div');
  thinkBody.className = 'think-body';
  think.appendChild(summary);
  think.appendChild(thinkBody);
  const bubble = document.createElement('div');
  bubble.className = 'bubble';
  bubble.textContent = text;
  const meta = document.createElement('div');
  meta.className = 'meta';
  if (role === 'bot') wrap.appendChild(think);
  wrap.appendChild(bubble);
  wrap.appendChild(meta);
  chat.appendChild(wrap);
  chat.scrollTop = chat.scrollHeight;
  return { bubble, meta, think, thinkBody };
}

async function refreshStatus() {
  try {
    const r = await fetch('/api/status');
    const s = await r.json();
    modeBadge.textContent = s.short_mode;
    statusLine.textContent = `${s.model_label} | 权重 ${s.weight_gib.toFixed(2)} GiB | DSpark ${s.draft_mb.toFixed(0)} MB | 剩余显存 ${s.vram_free_mib.toFixed(0)}/${s.vram_total_mib.toFixed(0)} MiB`;
    ctxInfo.textContent = `KV 上下文: ${s.ctx_pos} / ${s.max_ctx}`;
  } catch (e) {
    statusLine.textContent = '连接失败: ' + e;
  }
}

async function sendMessage(text) {
  const msg = (text ?? input.value).trim();
  if (!msg || controller) return;
  input.value = '';
  input.style.height = '44px';
  appendMsg('user', msg);
  const bot = appendMsg('bot', '');
  bot.bubble.classList.add('cursor');
  bot.meta.textContent = 'Prefill / 生成中…';
  setBusy(true);
  controller = new AbortController();

  try {
    const maxNew = Math.max(16, Math.min(10240, parseInt(maxTokensEl.value || '10240', 10)));
    const tempVal = Math.max(0, Math.min(2, parseFloat(tempEl.value || '0.6')));
    const repVal = Math.max(1, Math.min(2, parseFloat(repEl.value || '1.0')));
    const freqVal = Math.max(0, Math.min(2, parseFloat(freqEl.value || '0.0')));
    const resp = await fetch('/api/chat', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        message: msg,
        max_tokens: maxNew,
        enable_thinking: !!thinkToggle.checked,
        temperature: tempVal,
        top_p: 0.95,
        repetition_penalty: repVal,
        frequency_penalty: freqVal,
      }),
      signal: controller.signal,
    });
    if (!resp.ok) throw new Error('HTTP ' + resp.status);

    const reader = resp.body.getReader();
    const decoder = new TextDecoder();
    let buf = '';
    while (true) {
      const { value, done } = await reader.read();
      if (done) break;
      buf += decoder.decode(value, { stream: true });
      const parts = buf.split('\n\n');
      buf = parts.pop();
      for (const part of parts) {
        if (!part.startsWith('data: ')) continue;
        const data = JSON.parse(part.slice(6));
        if (data.reasoning) {
          bot.think.style.display = 'block';
          bot.thinkBody.textContent += data.reasoning;
          chat.scrollTop = chat.scrollHeight;
        }
        if (data.delta) {
          bot.bubble.textContent += data.delta;
          chat.scrollTop = chat.scrollHeight;
        }
        if (data.error) {
          bot.bubble.textContent += '\n[错误] ' + data.error;
        }
        if (data.done && data.stats) {
          const st = data.stats;
          bot.meta.textContent = `${st.tokens} tok | ${st.tps.toFixed(1)} t/s | prefill ${st.prefill_ms.toFixed(1)} ms (${st.prompt_toks} tok) | acc ${st.acc}/${st.drafted} (${(100*st.acc/Math.max(1,st.drafted)).toFixed(1)}%) | mean_len ${st.mean_len.toFixed(2)} | ctx ${st.ctx_pos}`;
          ctxInfo.textContent = `KV 上下文: ${st.ctx_pos} / ${st.max_ctx}`;
        }
      }
    }
  } catch (e) {
    if (e.name === 'AbortError') {
      bot.meta.textContent = '已停止生成';
    } else {
      bot.bubble.textContent += '\n[连接错误] ' + e;
      bot.meta.textContent = '失败';
    }
  } finally {
    bot.bubble.classList.remove('cursor');
    controller = null;
    setBusy(false);
    input.focus();
  }
}

sendBtn.addEventListener('click', () => sendMessage());
stopBtn.addEventListener('click', () => { if (controller) controller.abort(); });
resetBtn.addEventListener('click', async () => {
  await fetch('/api/reset', { method: 'POST' });
  chat.querySelectorAll('.msg').forEach(el => el.remove());
  if (emptyState) emptyState.style.display = 'block';
  await refreshStatus();
});
input.addEventListener('keydown', (e) => {
  if (e.key === 'Enter' && !e.shiftKey) {
    e.preventDefault();
    sendMessage();
  }
});
input.addEventListener('input', () => {
  input.style.height = '44px';
  input.style.height = Math.min(160, input.scrollHeight) + 'px';
});
document.querySelectorAll('.chip').forEach(btn => {
  btn.addEventListener('click', () => sendMessage(btn.dataset.q));
});

refreshStatus();
</script>
</body>
</html>
"##;

enum SnapEntry {
    Fp16 { li: usize, sk: u64, sv: u64, b: usize },
    NvFp4 {
        li: usize,
        skf: u64, ske: u64, skg: u64,
        svf: u64, sve: u64, svg: u64,
        fp4_b: usize, e4_b: usize, gs_b: usize,
    },
}

struct ServerState {
    tgt: SparkTargetEngine,
    dft: DSparkDraftEngine,
    tok: Tokenizer,
    model_id: String,
    model_label: String,
    short_mode: String,
    pos: i32,
    first_turn: bool,
    cached_ids: Vec<i32>,
    snap_kv: Vec<SnapEntry>,
    snap_pos: usize,
    requests: u64,
    last_prefill_ms: f64,
    last_decode_tps: f64,
    last_prompt_tokens: usize,
    last_completion_tokens: usize,
    last_prefix_reused: usize,
    last_snap_hit: bool,
    scale_search: bool,
    snap_bytes: usize,
}

impl ServerState {
    fn save_sliding_snapshot(&mut self, pos: usize) {
        for entry in &self.snap_kv {
            match *entry {
                SnapEntry::Fp16 { li, sk, sv, b } => {
                    let lw = &self.tgt.layers[li];
                    let _ = self.tgt.ctx.dtod_async(sk, lw.k_cache, b);
                    let _ = self.tgt.ctx.dtod_async(sv, lw.v_cache, b);
                }
                SnapEntry::NvFp4 { li, skf, ske, skg, svf, sve, svg, fp4_b, e4_b, gs_b } => {
                    if let Some(nv) = &self.tgt.nv {
                        let nl = &nv.layers[li];
                        let _ = self.tgt.ctx.dtod_async(skf, nl.k_fp4, fp4_b);
                        let _ = self.tgt.ctx.dtod_async(ske, nl.k_e4, e4_b);
                        let _ = self.tgt.ctx.dtod_async(skg, nl.k_gs, gs_b);
                        let _ = self.tgt.ctx.dtod_async(svf, nl.v_fp4, fp4_b);
                        let _ = self.tgt.ctx.dtod_async(sve, nl.v_e4, e4_b);
                        let _ = self.tgt.ctx.dtod_async(svg, nl.v_gs, gs_b);
                    }
                }
            }
        }
        self.snap_pos = pos;
    }

    fn restore_sliding_snapshot(&self) -> Result<(), String> {
        for entry in &self.snap_kv {
            match *entry {
                SnapEntry::Fp16 { li, sk, sv, b } => {
                    let lw = &self.tgt.layers[li];
                    self.tgt.ctx.dtod_async(lw.k_cache, sk, b)?;
                    self.tgt.ctx.dtod_async(lw.v_cache, sv, b)?;
                }
                SnapEntry::NvFp4 { li, skf, ske, skg, svf, sve, svg, fp4_b, e4_b, gs_b } => {
                    if let Some(nv) = &self.tgt.nv {
                        let nl = &nv.layers[li];
                        self.tgt.ctx.dtod_async(nl.k_fp4, skf, fp4_b)?;
                        self.tgt.ctx.dtod_async(nl.k_e4, ske, e4_b)?;
                        self.tgt.ctx.dtod_async(nl.k_gs, skg, gs_b)?;
                        self.tgt.ctx.dtod_async(nl.v_fp4, svf, fp4_b)?;
                        self.tgt.ctx.dtod_async(nl.v_e4, sve, e4_b)?;
                        self.tgt.ctx.dtod_async(nl.v_gs, svg, gs_b)?;
                    }
                }
            }
        }
        Ok(())
    }
}

fn detect_loop(toks: &[i32]) -> bool {
    let n = toks.len();
    if n < 48 {
        return false;
    }
    let win_start = n.saturating_sub(512);
    let pat16 = &toks[n - 16..n];
    let mut hits16 = 0usize;
    let mut i = win_start;
    while i + 16 <= n - 16 {
        if &toks[i..i + 16] == pat16 {
            hits16 += 1;
            if hits16 >= 2 {
                return true;
            }
            i += 16;
        } else {
            i += 1;
        }
    }
    if n >= 64 {
        let w2 = n.saturating_sub(1024);
        let pat32 = &toks[n - 32..n];
        let mut j = w2;
        while j + 32 <= n - 32 {
            if &toks[j..j + 32] == pat32 {
                return true;
            }
            j += 1;
        }
    }
    false
}

fn sample_from_logits(
    logits: &mut [f32],
    history: &[i32],
    temp: f32,
    top_p: f32,
    rep_pen: f32,
    freq_pen: f32,
    rng_state: &mut u64,
) -> i32 {
    let vocab = logits.len();
    if (rep_pen - 1.0).abs() > 1e-4 || freq_pen.abs() > 1e-4 {
        let mut counts = std::collections::HashMap::<i32, usize>::new();
        let start = history.len().saturating_sub(512);
        for &tok in &history[start..] {
            if tok >= 0 && (tok as usize) < vocab {
                *counts.entry(tok).or_insert(0) += 1;
            }
        }
        for (tok, cnt) in counts {
            let l = &mut logits[tok as usize];
            if (rep_pen - 1.0).abs() > 1e-4 {
                *l = if *l > 0.0 { *l / rep_pen } else { *l * rep_pen };
            }
            if freq_pen.abs() > 1e-4 {
                *l -= freq_pen * cnt as f32;
            }
        }
    }
    if temp <= 1e-4 {
        let mut best_i = 0usize;
        let mut best_v = f32::NEG_INFINITY;
        for (i, &v) in logits.iter().enumerate() {
            if v > best_v {
                best_v = v;
                best_i = i;
            }
        }
        return best_i as i32;
    }
    let inv_t = 1.0 / temp;
    let mut max_l = f32::NEG_INFINITY;
    for &v in logits.iter() {
        if v > max_l {
            max_l = v;
        }
    }
    let mut cands: Vec<(usize, f32)> = Vec::with_capacity(256);
    for (i, &v) in logits.iter().enumerate() {
        let z = (v - max_l) * inv_t;
        if z > -16.0 {
            cands.push((i, z.exp()));
        }
    }
    if cands.is_empty() {
        return 0;
    }
    cands.sort_unstable_by(|a, b| b.1.total_cmp(&a.1));
    let total: f32 = cands.iter().map(|x| x.1).sum();
    let p_lim = top_p.clamp(0.01, 1.0) * total;
    let mut cum = 0.0f32;
    let mut keep = 0usize;
    for &(_, p) in &cands {
        cum += p;
        keep += 1;
        if cum >= p_lim || keep >= 128 {
            break;
        }
    }
    // SplitMix64 PRNG
    *rng_state = rng_state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *rng_state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    let u = ((z >> 11) as f64) * (1.0 / ((1u64 << 53) as f64));
    let target = (u as f32) * cum;
    let mut acc = 0.0f32;
    for &(idx, p) in &cands[..keep] {
        acc += p;
        if acc >= target {
            return idx as i32;
        }
    }
    cands[0].0 as i32
}

fn read_http_request(stream: &mut TcpStream) -> Result<(String, String, Vec<u8>), String> {
    let mut buf = Vec::with_capacity(4096);
    let mut tmp = [0u8; 4096];
    let hdr_end = loop {
        let n = stream.read(&mut tmp).map_err(|e| format!("read: {e}"))?;
        if n == 0 {
            return Err("eof".to_string());
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break p + 4;
        }
        if buf.len() > 64 * 1024 {
            return Err("header too large".to_string());
        }
    };
    let hdr_str = String::from_utf8_lossy(&buf[..hdr_end]).to_string();
    let first_line = hdr_str.lines().next().unwrap_or("");
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let path = parts.next().unwrap_or("/").to_string();
    let mut content_len = 0usize;
    for line in hdr_str.lines().skip(1) {
        if let Some((k, v)) = line.split_once(':')
            && k.trim().eq_ignore_ascii_case("content-length")
        {
            content_len = v.trim().parse::<usize>().unwrap_or(0);
        }
    }
    let mut body = buf[hdr_end..].to_vec();
    while body.len() < content_len {
        let n = stream.read(&mut tmp).map_err(|e| format!("read body: {e}"))?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&tmp[..n]);
    }
    body.truncate(content_len);
    Ok((method, path, body))
}

fn send_response(stream: &mut TcpStream, status: &str, content_type: &str, body: &[u8]) {
    let hdr = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Headers: Content-Type, Authorization\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(hdr.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn send_sse_headers(stream: &mut TcpStream) -> bool {
    let sse_hdr = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream; charset=utf-8\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Headers: Content-Type, Authorization\r\nCache-Control: no-cache\r\nX-Accel-Buffering: no\r\nConnection: close\r\n\r\n";
    stream.write_all(sse_hdr.as_bytes()).is_ok() && stream.flush().is_ok()
}

fn send_sse_done(stream: &mut TcpStream) {
    let _ = stream.write_all(b"data: [DONE]\n\n");
    let _ = stream.flush();
}

fn send_sse_event(stream: &mut TcpStream, payload: &Value) -> bool {
    let line = format!("data: {}\n\n", payload);
    stream.write_all(line.as_bytes()).is_ok() && stream.flush().is_ok()
}

fn decode_ids(tok: &Tokenizer, ids: &[i32]) -> String {
    let u: Vec<u32> = ids.iter().map(|&x| x as u32).collect();
    tok.decode(&u, true).unwrap_or_default()
}

fn handle_chat(state: &mut ServerState, stream: &mut TcpStream, body: &[u8]) {
    let parsed: Value = match serde_json::from_slice(body) {
        Ok(v) => v,
        Err(e) => {
            send_response(stream, "400 Bad Request", "application/json", format!("{{\"error\":\"{e}\"}}").as_bytes());
            return;
        }
    };
    let msg = parsed.get("message").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if msg.is_empty() {
        send_response(stream, "400 Bad Request", "application/json", br#"{"error":"empty message"}"#);
        return;
    }
    let max_new = parsed
        .get("max_tokens")
        .and_then(|v| v.as_u64())
        .unwrap_or(10240)
        .clamp(16, 10240) as usize;
    let enable_thinking = parsed
        .get("enable_thinking")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let temperature = parsed
        .get("temperature")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.6)
        .max(0.0) as f32;
    let top_p = parsed
        .get("top_p")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.95) as f32;
    let rep_pen = parsed
        .get("repetition_penalty")
        .and_then(|v| v.as_f64())
        .unwrap_or(1.0)
        .max(0.1) as f32;
    let freq_pen = parsed
        .get("frequency_penalty")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0) as f32;
    let loop_escape = parsed
        .get("loop_escape")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let mut escape_remaining = 0usize;
    let mut loop_escapes = 0usize;
    let mut next_escape_check = 48usize;
    let use_custom_sampling =
        temperature > 1e-4 || (rep_pen - 1.0).abs() > 1e-4 || freq_pen.abs() > 1e-4;
    let mut rng_state = unix_secs()
        .wrapping_mul(0xD134_2543_DE82_EF95)
        .wrapping_add(msg.len() as u64);

    if !send_sse_headers(stream) {
        return;
    }

    let bot_open = if enable_thinking { "<|Bot|><think>" } else { "<|Bot|></think>" };
    let seg = if state.first_turn {
        state.first_turn = false;
        let sys = if enable_thinking {
            "<｜start▁of▁sentence｜><|System|>\nyou are a helpful assistant.\n`thinking_effort` guides on how much to think in your thinking channel (not including the response channel), supported values include `low` and `high`.\nNow the system is invoked with `thinking_effort=high`.<｜end▁of▁sentence｜>"
        } else {
            SYS_HDR
        };
        format!("{sys}<｜start▁of▁sentence｜><|User|>{msg}<｜end▁of▁sentence｜><｜start▁of▁sentence｜>{bot_open}")
    } else {
        format!("<｜end▁of▁sentence｜><｜start▁of▁sentence｜><|User|>{msg}<｜end▁of▁sentence｜><｜start▁of▁sentence｜>{bot_open}")
    };
    let prompt_ids: Vec<i32> = match state.tok.encode(seg.as_str(), false) {
        Ok(e) => e.get_ids().iter().map(|&x| x as i32).collect(),
        Err(e) => {
            let _ = send_sse_event(stream, &json!({ "error": format!("encode: {e}"), "done": true }));
            return;
        }
    };
    if (state.pos as usize) + prompt_ids.len() + 16 >= state.tgt.max_ctx {
        let _ = send_sse_event(stream, &json!({ "error": "上下文已满，请点击“新对话”清空 KV Cache", "done": true }));
        return;
    }

    let g8 = state.tgt.graph_m8.unwrap();
    let gd = state.dft.graph_draft.unwrap();
    let t_pf = Instant::now();
    let mut last_tok = 0i32;
    let tail_keep = prompt_ids.len().min(16);
    let bulk_end = prompt_ids.len() - tail_keep;
    for chunk in prompt_ids[..bulk_end].chunks(MAX_PREFILL_M) {
        let m = chunk.len();
        if let Err(e) = state.tgt.forward_prefill_with_loras(chunk, state.pos, false, false, &[]) {
            let _ = send_sse_event(stream, &json!({ "error": e, "done": true }));
            return;
        }
        state.pos += m as i32;
    }
    for chunk in prompt_ids[bulk_end..].chunks(BLOCK_SIZE + 1) {
        let m = chunk.len();
        if let Err(e) = state
            .tgt
            .set_pos(state.pos)
            .and_then(|_| state.tgt.embed_tokens(chunk))
            .and_then(|_| state.tgt.forward_graph_body(m, true, true))
            .and_then(|_| state.tgt.read_tokens(m))
            .and_then(|toks| {
                last_tok = toks[m - 1];
                state.dft.inject_ctx(&state.tgt, state.pos, m)
            })
        {
            let _ = send_sse_event(stream, &json!({ "error": e, "done": true }));
            return;
        }
        state.pos += m as i32;
    }
    let prefill_ms = t_pf.elapsed().as_secs_f64() * 1000.0;

    let mut out_ids = Vec::with_capacity(max_new);
    let mut sent_think_len = 0usize;
    let mut sent_len = 0usize;
    let mut think_closed = !enable_thinking;
    let mut client_alive = true;
    let emit_ui = |stream: &mut TcpStream,
                   tok: &Tokenizer,
                   out_ids: &[i32],
                   sent_think_len: &mut usize,
                   sent_len: &mut usize,
                   think_closed: &mut bool,
                   force: bool|
     -> bool {
        let full = decode_ids(tok, out_ids);
        if !force && full.ends_with('\u{FFFD}') {
            return true;
        }
        let body_str: &str = if !*think_closed {
            if let Some(p) = full.find("</think>") {
                let ts = &full[..p];
                if ts.len() > *sent_think_len && ts.is_char_boundary(*sent_think_len) {
                    let d = &ts[*sent_think_len..];
                    *sent_think_len = ts.len();
                    if !d.is_empty() && !send_sse_event(stream, &json!({ "reasoning": d })) {
                        return false;
                    }
                }
                *think_closed = true;
                full[p + "</think>".len()..].trim_start()
            } else {
                let safe_end = if force { full.len() } else { safe_partial_tag_len(&full, "</think>") };
                if safe_end > *sent_think_len && full.is_char_boundary(*sent_think_len) && full.is_char_boundary(safe_end) {
                    let d = &full[*sent_think_len..safe_end];
                    *sent_think_len = safe_end;
                    if !d.is_empty() {
                        return send_sse_event(stream, &json!({ "reasoning": d }));
                    }
                }
                return true;
            }
        } else if enable_thinking {
            if let Some(p) = full.find("</think>") {
                full[p + "</think>".len()..].trim_start()
            } else {
                ""
            }
        } else {
            &full
        };
        if body_str.len() > *sent_len && body_str.is_char_boundary(*sent_len) {
            let d = &body_str[*sent_len..];
            *sent_len = body_str.len();
            if !d.is_empty() {
                return send_sse_event(stream, &json!({ "delta": d }));
            }
        }
        true
    };
    if last_tok != 1 && last_tok != 0 {
        out_ids.push(last_tok);
        client_alive = emit_ui(stream, &state.tok, &out_ids, &mut sent_think_len, &mut sent_len, &mut think_closed, false);
    }

    let mut anchor = last_tok;
    let (mut steps, mut drafted, mut acc) = (0usize, 0usize, 0usize);
    let row_b = spark_cuda::model::VOCAB * 4;
    let mut raw_logits = if use_custom_sampling {
        vec![0u8; (BLOCK_SIZE + 1) * row_b]
    } else {
        Vec::new()
    };
    let t_wall = Instant::now();
    while client_alive && out_ids.len() < max_new && (state.pos as usize) + BLOCK_SIZE + 2 < state.tgt.max_ctx {
        steps += 1;
        let step_res = state
            .dft
            .set_draft_inputs(&state.tgt, state.pos, anchor)
            .and_then(|_| state.tgt.ctx.launch_graph(gd))
            .and_then(|_| state.dft.read_draft_toks_and_confs(&state.tgt));
        let (draft_toks, _confs) = match step_res {
            Ok(v) => v,
            Err(e) => {
                let _ = send_sse_event(stream, &json!({ "error": e, "done": true }));
                return;
            }
        };
        drafted += BLOCK_SIZE;

        let mut ver_in = [0i32; BLOCK_SIZE + 1];
        ver_in[0] = anchor;
        ver_in[1..].copy_from_slice(&draft_toks);
        if loop_escape
            && escape_remaining == 0
            && out_ids.len() >= next_escape_check
            && loop_escapes < 12
            && detect_loop(&out_ids)
        {
            loop_escapes += 1;
            escape_remaining = 64;
            let cooldown = 64usize << loop_escapes.min(4);
            next_escape_check = out_ids.len() + cooldown;
        }
        let step_sampling = use_custom_sampling || escape_remaining > 0;
        let eff_temp = if escape_remaining > 0 { temperature.max(0.85) } else { temperature };
        let eff_rep = if escape_remaining > 0 { rep_pen.max(1.08) } else { rep_pen };
        let tgt_toks = match state
            .tgt
            .set_pos(state.pos)
            .and_then(|_| state.tgt.embed_tokens(&ver_in))
            .and_then(|_| state.tgt.ctx.launch_graph(g8))
            .and_then(|_| {
                if !step_sampling {
                    state.tgt.read_tokens(BLOCK_SIZE + 1)
                } else {
                    state.tgt.ctx.dtoh_sync(&mut raw_logits, state.tgt.d_logits)?;
                    let mut toks = Vec::with_capacity(BLOCK_SIZE + 1);
                    let mut hist = out_ids.clone();
                    for i in 0..=BLOCK_SIZE {
                        let off = i * row_b;
                        let mut row: Vec<f32> = raw_logits[off..off + row_b]
                            .chunks_exact(4)
                            .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                            .collect();
                        let t = sample_from_logits(
                            &mut row,
                            &hist,
                            eff_temp,
                            top_p,
                            eff_rep,
                            freq_pen,
                            &mut rng_state,
                        );
                        toks.push(t);
                        hist.push(t);
                        if t == 1 || (i < BLOCK_SIZE && t != draft_toks[i]) {
                            break;
                        }
                    }
                    while toks.len() < BLOCK_SIZE + 1 {
                        toks.push(0);
                    }
                    Ok(toks)
                }
            })
        {
            Ok(v) => v,
            Err(e) => {
                let _ = send_sse_event(stream, &json!({ "error": e, "done": true }));
                return;
            }
        };

        let mut n_acc = 1usize;
        let mut next_anchor = tgt_toks[0];
        let mut done = false;
        for i in 0..=BLOCK_SIZE {
            let tt = tgt_toks[i];
            if tt == 1 {
                n_acc = i + 1;
                done = true;
                break;
            }
            out_ids.push(tt);
            if out_ids.len() >= max_new {
                n_acc = i + 1;
                done = true;
                break;
            }
            if i < BLOCK_SIZE && tt == draft_toks[i] {
                acc += 1;
                n_acc = i + 2;
                continue;
            }
            n_acc = i + 1;
            next_anchor = tt;
            break;
        }
        if let Err(e) = state.dft.inject_ctx(&state.tgt, state.pos, n_acc) {
            let _ = send_sse_event(stream, &json!({ "error": e, "done": true }));
            return;
        }
        state.pos += n_acc as i32;
        escape_remaining = escape_remaining.saturating_sub(n_acc);
        anchor = next_anchor;

        if client_alive {
            client_alive = emit_ui(stream, &state.tok, &out_ids, &mut sent_think_len, &mut sent_len, &mut think_closed, done);
        }
        if done {
            break;
        }
    }

    let wall_ms = t_wall.elapsed().as_secs_f64() * 1000.0;
    let tokens = out_ids.len();
    let tps = tokens as f64 / (wall_ms / 1000.0).max(1e-9);
    let mean_len = tokens as f64 / steps.max(1) as f64;
    if client_alive {
        let _ = emit_ui(stream, &state.tok, &out_ids, &mut sent_think_len, &mut sent_len, &mut think_closed, true);
        let _ = send_sse_event(
            stream,
            &json!({
                "done": true,
                "stats": {
                    "tokens": tokens,
                    "wall_ms": wall_ms,
                    "tps": tps,
                    "prefill_ms": prefill_ms,
                    "prompt_toks": prompt_ids.len(),
                    "acc": acc,
                    "drafted": drafted,
                    "mean_len": mean_len,
                    "ctx_pos": state.pos,
                    "max_ctx": state.tgt.max_ctx,
                }
            }),
        );
    }
    state.cached_ids.clear();
    state.snap_pos = 0;
    state.requests += 1;
    state.last_prefill_ms = prefill_ms;
    state.last_decode_tps = tps;
    state.last_prompt_tokens = prompt_ids.len();
    state.last_completion_tokens = tokens;
    state.last_prefix_reused = 0;
    state.last_snap_hit = false;
}

fn extract_content_text(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(arr)) => arr
            .iter()
            .filter_map(|item| {
                if item.get("type").and_then(|t| t.as_str()) == Some("text") {
                    item.get("text").and_then(|t| t.as_str())
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
            .join(""),
        _ => String::new(),
    }
}

fn format_spark_chat_prompt(
    messages: &[Value],
    tools: Option<&Vec<Value>>,
    enable_thinking: bool,
    reasoning_effort: &str,
) -> String {
    let mut initial_system = String::new();
    if let Some(first) = messages.first()
        && first.get("role").and_then(|r| r.as_str()) == Some("system")
    {
        initial_system = extract_content_text(first.get("content"));
    }
    let mut out = String::from("<｜start▁of▁sentence｜><|System|>\nyou are a helpful assistant.");
    if enable_thinking {
        let effort = if reasoning_effort == "low" { "low" } else { "high" };
        out.push_str("\n`thinking_effort` guides on how much to think in your thinking channel (not including the response channel), supported values include `low` and `high`.\nNow the system is invoked with `thinking_effort=");
        out.push_str(effort);
        out.push_str("`.");
    }
    if let Some(tool_list) = tools
        && !tool_list.is_empty()
    {
        out.push_str("\n\n## Tools\nYou have access to the following functions:\n<tools>");
        for tool in tool_list {
            let func = tool.get("function").unwrap_or(tool);
            out.push('\n');
            out.push_str(&func.to_string());
        }
        out.push_str("\n</tools>");
    }
    if !initial_system.is_empty() {
        out.push_str("\n\n");
        out.push_str(&initial_system);
    }
    out.push_str("<｜end▁of▁sentence｜>");
    for (idx, m) in messages.iter().enumerate() {
        let role = m.get("role").and_then(|r| r.as_str()).unwrap_or("user");
        let content = extract_content_text(m.get("content"));
        match role {
            "system" if idx == 0 => {}
            "system" => {
                out.push_str("<｜start▁of▁sentence｜><|System|>\n");
                out.push_str(&content);
                out.push_str("<｜end▁of▁sentence｜>");
            }
            "user" => {
                out.push_str("<｜start▁of▁sentence｜><|User|>");
                out.push_str(&content);
                out.push_str("<｜end▁of▁sentence｜>");
            }
            "assistant" => {
                out.push_str("<｜start▁of▁sentence｜><|Bot|>");
                let reasoning = m
                    .get("reasoning_content")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if !reasoning.is_empty() {
                    out.push_str("<think>");
                    out.push_str(reasoning);
                    out.push_str("</think>");
                } else {
                    out.push_str("</think>");
                }
                out.push_str(&content);
                if let Some(tcs) = m.get("tool_calls").and_then(|v| v.as_array()) {
                    for tc in tcs {
                        if let Some(f) = tc.get("function")
                            && let Some(name) = f.get("name").and_then(|n| n.as_str())
                        {
                            out.push_str("<tool_call>");
                            out.push_str(name);
                            if let Some(args_str) = f.get("arguments").and_then(|a| a.as_str())
                                && let Ok(Value::Object(map)) = serde_json::from_str::<Value>(args_str)
                            {
                                for (k, v) in map {
                                    out.push_str("<arg_key>");
                                    out.push_str(&k);
                                    out.push_str("</arg_key><arg_value>");
                                    match v {
                                        Value::String(s) => out.push_str(&s),
                                        other => out.push_str(&other.to_string()),
                                    }
                                    out.push_str("</arg_value>");
                                }
                            }
                            out.push_str("</tool_call>");
                        }
                    }
                }
                out.push_str("<｜end▁of▁sentence｜>");
            }
            "tool" => {
                let prev_is_tool = idx > 0
                    && messages[idx - 1].get("role").and_then(|r| r.as_str()) == Some("tool");
                let next_is_tool = idx + 1 < messages.len()
                    && messages[idx + 1].get("role").and_then(|r| r.as_str()) == Some("tool");
                if !prev_is_tool {
                    out.push_str("<｜start▁of▁sentence｜><|Tool|>");
                }
                out.push_str("<tool_response>");
                out.push_str(&content);
                out.push_str("</tool_response>");
                if !next_is_tool {
                    out.push_str("<｜end▁of▁sentence｜>");
                }
            }
            _ => {
                out.push_str("<｜start▁of▁sentence｜><|User|>");
                out.push_str(&content);
                out.push_str("<｜end▁of▁sentence｜>");
            }
        }
    }
    if enable_thinking {
        out.push_str("<｜start▁of▁sentence｜><|Bot|><think>");
    } else {
        out.push_str("<｜start▁of▁sentence｜><|Bot|></think>");
    }
    out
}

fn unix_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn find_tool_arg_type(tools: Option<&Vec<Value>>, tool_name: &str, arg_key: &str) -> Option<String> {
    let list = tools?;
    for tool in list {
        let func = tool.get("function").unwrap_or(tool);
        if func.get("name").and_then(|n| n.as_str()) != Some(tool_name) {
            continue;
        }
        return func
            .get("parameters")
            .and_then(|p| p.get("properties"))
            .and_then(|props| props.get(arg_key))
            .and_then(|spec| spec.get("type"))
            .and_then(|t| t.as_str())
            .map(|s| s.to_string());
    }
    None
}

fn coerce_tool_arg(val_raw: &str, expected_type: Option<&str>) -> Value {
    let trimmed = val_raw.trim();
    match expected_type {
        Some("integer") | Some("number") | Some("boolean") | Some("array") | Some("object") => {
            if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
                return v;
            }
            Value::String(val_raw.to_string())
        }
        Some("string") => Value::String(val_raw.to_string()),
        _ => {
            if (trimmed.starts_with('{') && trimmed.ends_with('}'))
                || (trimmed.starts_with('[') && trimmed.ends_with(']'))
                || trimmed == "true"
                || trimmed == "false"
            {
                if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
                    return v;
                }
            }
            Value::String(val_raw.to_string())
        }
    }
}

fn parse_spark_tool_calls(raw: &str, tools: Option<&Vec<Value>>, call_prefix: &str) -> (String, Vec<Value>) {
    let mut text_parts = Vec::new();
    let mut calls = Vec::new();
    let mut rest = raw;
    let open_tag = "<tool_call>";
    let close_tag = "</tool_call>";
    while let Some(start) = rest.find(open_tag) {
        let before = &rest[..start];
        if !before.is_empty() {
            text_parts.push(before);
        }
        let after_open = &rest[start + open_tag.len()..];
        let Some(end) = after_open.find(close_tag) else {
            // Incomplete or unclosed tag — keep verbatim as plain text
            text_parts.push(&rest[start..]);
            rest = "";
            break;
        };
        let inner = &after_open[..end];
        rest = &after_open[end + close_tag.len()..];

        let (name_raw, args_raw) = match inner.find("<arg_key>") {
            Some(p) => (&inner[..p], &inner[p..]),
            None => (inner, ""),
        };
        let name = name_raw.trim();
        if name.is_empty() {
            continue;
        }
        let mut args_map = serde_json::Map::new();
        let mut a_rest = args_raw;
        while let Some(ks) = a_rest.find("<arg_key>") {
            let after_ks = &a_rest[ks + "<arg_key>".len()..];
            let Some(ke) = after_ks.find("</arg_key>") else { break };
            let key = after_ks[..ke].trim();
            let after_ke = &after_ks[ke + "</arg_key>".len()..];
            let Some(vs) = after_ke.find("<arg_value>") else { break };
            let after_vs = &after_ke[vs + "<arg_value>".len()..];
            let Some(ve) = after_vs.find("</arg_value>") else { break };
            let val_raw = &after_vs[..ve];
            a_rest = &after_vs[ve + "</arg_value>".len()..];
            if !key.is_empty() {
                let expected = find_tool_arg_type(tools, name, key);
                args_map.insert(key.to_string(), coerce_tool_arg(val_raw, expected.as_deref()));
            }
        }
        let args_json = Value::Object(args_map).to_string();
        let idx = calls.len();
        calls.push(json!({
            "id": format!("{call_prefix}_{idx}"),
            "type": "function",
            "function": {
                "name": name,
                "arguments": args_json,
            }
        }));
    }
    if !rest.is_empty() {
        text_parts.push(rest);
    }
    (text_parts.join("").trim().to_string(), calls)
}

fn safe_partial_tag_len(s: &str, needle: &str) -> usize {
    if let Some(p) = s.find(needle) {
        return p;
    }
    let max_k = (needle.len() - 1).min(s.len());
    for k in (1..=max_k).rev() {
        if s.ends_with(&needle[..k]) {
            return s.len() - k;
        }
    }
    s.len()
}

fn safe_pre_tool_prefix_len(s: &str) -> usize {
    safe_partial_tag_len(s, "<tool_call>")
}

fn split_think_output(raw: &str, enable_thinking: bool) -> (String, String) {
    if !enable_thinking {
        return (String::new(), raw.to_string());
    }
    if let Some(p) = raw.find("</think>") {
        let reasoning = raw[..p].trim().to_string();
        let after = raw[p + "</think>".len()..].trim_start().to_string();
        (reasoning, after)
    } else {
        (raw.trim().to_string(), String::new())
    }
}

fn handle_openai_chat(state: &mut ServerState, stream: &mut TcpStream, body: &[u8]) {
    let parsed: Value = match serde_json::from_slice(body) {
        Ok(v) => v,
        Err(e) => {
            let err = json!({ "error": { "message": format!("invalid json: {e}"), "type": "invalid_request_error" } });
            send_response(stream, "400 Bad Request", "application/json; charset=utf-8", err.to_string().as_bytes());
            return;
        }
    };
    let Some(messages) = parsed.get("messages").and_then(|v| v.as_array()) else {
        let err = json!({ "error": { "message": "missing messages array", "type": "invalid_request_error" } });
        send_response(stream, "400 Bad Request", "application/json; charset=utf-8", err.to_string().as_bytes());
        return;
    };
    let stream_mode = parsed.get("stream").and_then(|v| v.as_bool()).unwrap_or(false);
    let max_new = parsed
        .get("max_completion_tokens")
        .or_else(|| parsed.get("max_tokens"))
        .and_then(|v| v.as_u64())
        .unwrap_or(10240)
        .clamp(1, 16384) as usize;
    let temperature = parsed
        .get("temperature")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0)
        .max(0.0) as f32;
    let top_p = parsed
        .get("top_p")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.95) as f32;
    let rep_pen = parsed
        .get("repetition_penalty")
        .and_then(|v| v.as_f64())
        .unwrap_or(1.0)
        .max(0.1) as f32;
    let freq_pen = parsed
        .get("frequency_penalty")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0) as f32;
    let loop_escape = parsed
        .get("loop_escape")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let mut escape_remaining = 0usize;
    let mut loop_escapes = 0usize;
    let mut next_escape_check = 48usize;
    let use_custom_sampling =
        temperature > 1e-4 || (rep_pen - 1.0).abs() > 1e-4 || freq_pen.abs() > 1e-4;
    let mut rng_state = unix_secs()
        .wrapping_mul(0xD134_2543_DE82_EF95)
        .wrapping_add(prompt_ids_len_seed(parsed.get("seed")));
    let reasoning_effort = parsed
        .get("reasoning_effort")
        .and_then(|v| v.as_str())
        .unwrap_or("high");
    let enable_thinking = parsed
        .get("enable_thinking")
        .and_then(|v| v.as_bool())
        .or_else(|| {
            parsed
                .get("chat_template_kwargs")
                .and_then(|k| k.get("enable_thinking"))
                .and_then(|v| v.as_bool())
        })
        .unwrap_or_else(|| reasoning_effort != "none");
    let tools = parsed.get("tools").and_then(|v| v.as_array());
    let prompt_str = format_spark_chat_prompt(messages, tools, enable_thinking, reasoning_effort);
    let prompt_ids: Vec<i32> = match state.tok.encode(prompt_str.as_str(), false) {
        Ok(e) => e.get_ids().iter().map(|&x| x as i32).collect(),
        Err(e) => {
            let err = json!({ "error": { "message": format!("encode: {e}"), "type": "server_error" } });
            send_response(stream, "500 Internal Server Error", "application/json; charset=utf-8", err.to_string().as_bytes());
            return;
        }
    };
    if prompt_ids.is_empty() || prompt_ids.len() + 32 >= state.tgt.max_ctx {
        let msg = format!(
            "prompt ({} tokens) exceeds context limit ({})",
            prompt_ids.len(),
            state.tgt.max_ctx
        );
        let err = json!({ "error": { "message": msg, "type": "invalid_request_error" } });
        send_response(stream, "400 Bad Request", "application/json; charset=utf-8", err.to_string().as_bytes());
        return;
    }

    let created = unix_secs();
    let req_id = format!("chatcmpl-nvfp4-{created}");
    let model_id = state.model_id.clone();

    if stream_mode && !send_sse_headers(stream) {
        return;
    }

    let t_pf = Instant::now();
    // Exact causal + sliding-window (cap=1024, win=512) prefix reuse:
    // keep KV valid whenever rewind distance <= 512 so ring buffer still covers [shared_len-512..shared_len).
    let shared_raw = state
        .cached_ids
        .iter()
        .zip(&prompt_ids)
        .take_while(|(a, b)| a == b)
        .count();
    let old_pos = state.pos as usize;
    // Clamp to actual committed KV length: when previous turn hit finish_reason="length",
    // the last token in out_ids was pushed into cached_ids without being written into KV (shared_raw == old_pos + 1).
    let direct_len = shared_raw.min(old_pos);
    let snap_len = shared_raw.min(state.snap_pos);
    let can_direct = direct_len > 0
        && (old_pos - direct_len) <= 512
        && direct_len < prompt_ids.len();
    let can_snap = !can_direct
        && state.snap_pos > 0
        && snap_len > 0
        && (state.snap_pos - snap_len) <= 512
        && snap_len < prompt_ids.len();
    let start_idx = if can_direct {
        state.pos = direct_len as i32;
        direct_len
    } else if can_snap && state.restore_sliding_snapshot().is_ok() {
        state.pos = snap_len as i32;
        snap_len
    } else {
        // Attention is strictly causal (p <= pos_q), so setting pos=0 skips zeroing 5.6 GiB KV cache!
        let _ = state.tgt.set_pos(0);
        let _ = state.dft.clear_kv(&state.tgt);
        state.pos = 0;
        state.cached_ids.clear();
        state.snap_pos = 0;
        0
    };
    let reused_via_snap = can_snap && start_idx == snap_len;
    state.first_turn = false;

    // Fast batched prefill (256 tok/chunk) for bulk prefix + tiny 16-tok tail with DSpark context capture
    let mut last_tok = 0i32;
    let rem = prompt_ids.len() - start_idx;
    let tail_keep = rem.min(16);
    let bulk_end = prompt_ids.len() - tail_keep;
    for chunk in prompt_ids[start_idx..bulk_end].chunks(MAX_PREFILL_M) {
        let m = chunk.len();
        if let Err(e) = state.tgt.forward_prefill_with_loras(chunk, state.pos, false, false, &[]) {
            if stream_mode {
                let _ = send_sse_event(stream, &json!({ "error": { "message": e } }));
                send_sse_done(stream);
            } else {
                let err = json!({ "error": { "message": e, "type": "server_error" } });
                send_response(stream, "500 Internal Server Error", "application/json; charset=utf-8", err.to_string().as_bytes());
            }
            state.cached_ids.clear();
            return;
        }
        state.pos += m as i32;
    }
    for chunk in prompt_ids[bulk_end..].chunks(BLOCK_SIZE + 1) {
        let m = chunk.len();
        if let Err(e) = state
            .tgt
            .set_pos(state.pos)
            .and_then(|_| state.tgt.embed_tokens(chunk))
            .and_then(|_| state.tgt.forward_graph_body(m, true, true))
            .and_then(|_| state.tgt.read_tokens(m))
            .and_then(|toks| {
                last_tok = toks[m - 1];
                state.dft.inject_ctx(&state.tgt, state.pos, m)
            })
        {
            if stream_mode {
                let _ = send_sse_event(stream, &json!({ "error": { "message": e } }));
                send_sse_done(stream);
            } else {
                let err = json!({ "error": { "message": e, "type": "server_error" } });
                send_response(stream, "500 Internal Server Error", "application/json; charset=utf-8", err.to_string().as_bytes());
            }
            state.cached_ids.clear();
            return;
        }
        state.pos += m as i32;
    }
    state.cached_ids = prompt_ids.clone();
    state.save_sliding_snapshot(prompt_ids.len());
    let prefill_ms = t_pf.elapsed().as_secs_f64() * 1000.0;

    let g8 = state.tgt.graph_m8.unwrap();
    let gd = state.dft.graph_draft.unwrap();
    let mut out_ids = Vec::with_capacity(max_new);
    let mut sent_think_len = 0usize;
    let mut sent_content_len = 0usize;
    let mut think_closed = !enable_thinking;
    let mut client_alive = true;
    let mut finish_reason = "stop";
    let mut tool_stream_suppressed = false;

    if stream_mode {
        client_alive = send_sse_event(
            stream,
            &json!({
                "id": req_id,
                "object": "chat.completion.chunk",
                "created": created,
                "model": model_id,
                "choices": [{ "index": 0, "delta": { "role": "assistant" }, "finish_reason": Value::Null }]
            }),
        );
    }

    let emit_safe_stream_content = |stream: &mut TcpStream,
                                    tok: &Tokenizer,
                                    out_ids: &[i32],
                                    sent_think_len: &mut usize,
                                    sent_content_len: &mut usize,
                                    think_closed: &mut bool,
                                    suppressed: &mut bool|
     -> bool {
        let full = decode_ids(tok, out_ids);
        if full.ends_with('\u{FFFD}') {
            return true;
        }
        let body_str: &str = if !*think_closed {
            if let Some(p) = full.find("</think>") {
                let think_seg = &full[..p];
                if think_seg.len() > *sent_think_len
                    && think_seg.is_char_boundary(*sent_think_len)
                {
                    let d = &think_seg[*sent_think_len..];
                    *sent_think_len = think_seg.len();
                    if !d.is_empty()
                        && !send_sse_event(
                            stream,
                            &json!({
                                "id": req_id,
                                "object": "chat.completion.chunk",
                                "created": created,
                                "model": model_id,
                                "choices": [{ "index": 0, "delta": { "reasoning_content": d }, "finish_reason": Value::Null }]
                            }),
                        )
                    {
                        return false;
                    }
                }
                *think_closed = true;
                full[p + "</think>".len()..].trim_start()
            } else {
                let safe_end = safe_partial_tag_len(&full, "</think>");
                if safe_end > *sent_think_len && full.is_char_boundary(*sent_think_len) && full.is_char_boundary(safe_end) {
                    let d = &full[*sent_think_len..safe_end];
                    *sent_think_len = safe_end;
                    if !d.is_empty() {
                        return send_sse_event(
                            stream,
                            &json!({
                                "id": req_id,
                                "object": "chat.completion.chunk",
                                "created": created,
                                "model": model_id,
                                "choices": [{ "index": 0, "delta": { "reasoning_content": d }, "finish_reason": Value::Null }]
                            }),
                        );
                    }
                }
                return true;
            }
        } else if enable_thinking {
            if let Some(p) = full.find("</think>") {
                full[p + "</think>".len()..].trim_start()
            } else {
                ""
            }
        } else {
            &full
        };
        if *suppressed || body_str.is_empty() {
            return true;
        }
        let safe_end = safe_pre_tool_prefix_len(body_str);
        if body_str.contains("<tool_call>") {
            *suppressed = true;
        }
        if safe_end > *sent_content_len
            && body_str.is_char_boundary(*sent_content_len)
            && body_str.is_char_boundary(safe_end)
        {
            let d = &body_str[*sent_content_len..safe_end];
            *sent_content_len = safe_end;
            if !d.is_empty() {
                return send_sse_event(
                    stream,
                    &json!({
                        "id": req_id,
                        "object": "chat.completion.chunk",
                        "created": created,
                        "model": model_id,
                        "choices": [{ "index": 0, "delta": { "content": d }, "finish_reason": Value::Null }]
                    }),
                );
            }
        }
        true
    };

    if last_tok != 1 && last_tok != 0 {
        out_ids.push(last_tok);
        if stream_mode && client_alive {
            client_alive = emit_safe_stream_content(
                stream,
                &state.tok,
                &out_ids,
                &mut sent_think_len,
                &mut sent_content_len,
                &mut think_closed,
                &mut tool_stream_suppressed,
            );
        }
    }

    let mut anchor = last_tok;
    let (mut steps, mut drafted, mut acc) = (0usize, 0usize, 0usize);
    let t_wall = Instant::now();
    while client_alive && out_ids.len() < max_new && (state.pos as usize) + BLOCK_SIZE + 2 < state.tgt.max_ctx {
        steps += 1;
        let (draft_toks, _confs) = match state
            .dft
            .set_draft_inputs(&state.tgt, state.pos, anchor)
            .and_then(|_| state.tgt.ctx.launch_graph(gd))
            .and_then(|_| state.dft.read_draft_toks_and_confs(&state.tgt))
        {
            Ok(v) => v,
            Err(e) => {
                if stream_mode {
                    let _ = send_sse_event(stream, &json!({ "error": { "message": e } }));
                    send_sse_done(stream);
                } else {
                    let err = json!({ "error": { "message": e, "type": "server_error" } });
                    send_response(stream, "500 Internal Server Error", "application/json; charset=utf-8", err.to_string().as_bytes());
                }
                state.cached_ids.clear();
                return;
            }
        };
        drafted += BLOCK_SIZE;

        let mut ver_in = [0i32; BLOCK_SIZE + 1];
        ver_in[0] = anchor;
        ver_in[1..].copy_from_slice(&draft_toks);
        if loop_escape
            && escape_remaining == 0
            && out_ids.len() >= next_escape_check
            && loop_escapes < 12
            && detect_loop(&out_ids)
        {
            loop_escapes += 1;
            escape_remaining = 64;
            let cooldown = 64usize << loop_escapes.min(4);
            next_escape_check = out_ids.len() + cooldown;
        }
        let step_sampling = use_custom_sampling || escape_remaining > 0;
        let eff_temp = if escape_remaining > 0 { temperature.max(0.85) } else { temperature };
        let eff_rep = if escape_remaining > 0 { rep_pen.max(1.08) } else { rep_pen };
        let tgt_toks = match state
            .tgt
            .set_pos(state.pos)
            .and_then(|_| state.tgt.embed_tokens(&ver_in))
            .and_then(|_| state.tgt.ctx.launch_graph(g8))
            .and_then(|_| {
                if !step_sampling {
                    state.tgt.read_tokens(BLOCK_SIZE + 1)
                } else {
                    let row_b = spark_cuda::model::VOCAB * 4;
                    let mut raw = vec![0u8; (BLOCK_SIZE + 1) * row_b];
                    state.tgt.ctx.dtoh_sync(&mut raw, state.tgt.d_logits)?;
                    let mut toks = Vec::with_capacity(BLOCK_SIZE + 1);
                    let mut hist = out_ids.clone();
                    for i in 0..=BLOCK_SIZE {
                        let off = i * row_b;
                        let mut row: Vec<f32> = raw[off..off + row_b]
                            .chunks_exact(4)
                            .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                            .collect();
                        let t = sample_from_logits(
                            &mut row,
                            &hist,
                            eff_temp,
                            top_p,
                            eff_rep,
                            freq_pen,
                            &mut rng_state,
                        );
                        toks.push(t);
                        hist.push(t);
                        if t == 1 || (i < BLOCK_SIZE && t != draft_toks[i]) {
                            break;
                        }
                    }
                    while toks.len() < BLOCK_SIZE + 1 {
                        toks.push(0);
                    }
                    Ok(toks)
                }
            })
        {
            Ok(v) => v,
            Err(e) => {
                if stream_mode {
                    let _ = send_sse_event(stream, &json!({ "error": { "message": e } }));
                    send_sse_done(stream);
                } else {
                    let err = json!({ "error": { "message": e, "type": "server_error" } });
                    send_response(stream, "500 Internal Server Error", "application/json; charset=utf-8", err.to_string().as_bytes());
                }
                state.cached_ids.clear();
                return;
            }
        };

        let mut n_acc = 1usize;
        let mut next_anchor = tgt_toks[0];
        let mut done = false;
        for i in 0..=BLOCK_SIZE {
            let tt = tgt_toks[i];
            if tt == 1 {
                n_acc = i + 1;
                finish_reason = "stop";
                done = true;
                break;
            }
            out_ids.push(tt);
            if out_ids.len() >= max_new {
                n_acc = i + 1;
                finish_reason = "length";
                done = true;
                break;
            }
            if i < BLOCK_SIZE && tt == draft_toks[i] {
                acc += 1;
                n_acc = i + 2;
                continue;
            }
            n_acc = i + 1;
            next_anchor = tt;
            break;
        }
        if let Err(e) = state.dft.inject_ctx(&state.tgt, state.pos, n_acc) {
            state.cached_ids.clear();
            if stream_mode {
                let _ = send_sse_event(stream, &json!({ "error": { "message": e } }));
                send_sse_done(stream);
            } else {
                let err = json!({ "error": { "message": e, "type": "server_error" } });
                send_response(stream, "500 Internal Server Error", "application/json; charset=utf-8", err.to_string().as_bytes());
            }
            return;
        }
        state.pos += n_acc as i32;
        escape_remaining = escape_remaining.saturating_sub(n_acc);
        anchor = next_anchor;

        if stream_mode && client_alive && !done {
            client_alive = emit_safe_stream_content(
                stream,
                &state.tok,
                &out_ids,
                &mut sent_think_len,
                &mut sent_content_len,
                &mut think_closed,
                &mut tool_stream_suppressed,
            );
        }
        if done {
            break;
        }
    }

    // Preserve committed KV prefix across turns (both stop and tool_calls!) so next TTFT is ~50ms!
    state.cached_ids.extend_from_slice(&out_ids);

    let raw_full = decode_ids(&state.tok, &out_ids);
    let (reasoning_content, raw_content) = split_think_output(&raw_full, enable_thinking);
    let call_prefix = format!("call_{created}");
    let (clean_content, tool_calls) = parse_spark_tool_calls(&raw_content, tools, &call_prefix);
    let has_tool_calls = !tool_calls.is_empty();
    if has_tool_calls {
        finish_reason = "tool_calls";
    }

    let wall_ms = t_wall.elapsed().as_secs_f64() * 1000.0;
    let completion_tokens = out_ids.len();
    let prompt_tokens = prompt_ids.len();
    let tps = completion_tokens as f64 / (wall_ms / 1000.0).max(1e-9);
    let mean_len = completion_tokens as f64 / steps.max(1) as f64;
    let timings = json!({
        "prompt_ms": prefill_ms,
        "predicted_ms": wall_ms,
        "predicted_per_second": tps,
        "draft_accepted": acc,
        "draft_total": drafted,
        "mean_len": mean_len,
        "prefix_reused_tokens": start_idx,
        "snap_restored": reused_via_snap,
    });
    state.requests += 1;
    state.last_prefill_ms = prefill_ms;
    state.last_decode_tps = tps;
    state.last_prompt_tokens = prompt_tokens;
    state.last_completion_tokens = completion_tokens;
    state.last_prefix_reused = start_idx;
    state.last_snap_hit = reused_via_snap;

    if stream_mode {
        if client_alive {
            if !think_closed && reasoning_content.len() > sent_think_len && reasoning_content.is_char_boundary(sent_think_len) {
                let d = &reasoning_content[sent_think_len..];
                if !d.is_empty() {
                    let _ = send_sse_event(
                        stream,
                        &json!({
                            "id": req_id,
                            "object": "chat.completion.chunk",
                            "created": created,
                            "model": model_id,
                            "choices": [{ "index": 0, "delta": { "reasoning_content": d }, "finish_reason": Value::Null }]
                        }),
                    );
                }
            }
            if has_tool_calls {
                for (i, tc) in tool_calls.iter().enumerate() {
                    let _ = send_sse_event(
                        stream,
                        &json!({
                            "id": req_id,
                            "object": "chat.completion.chunk",
                            "created": created,
                            "model": model_id,
                            "choices": [{
                                "index": 0,
                                "delta": {
                                    "tool_calls": [{
                                        "index": i,
                                        "id": tc["id"],
                                        "type": "function",
                                        "function": tc["function"],
                                    }]
                                },
                                "finish_reason": Value::Null,
                            }]
                        }),
                    );
                }
            } else if raw_content.len() > sent_content_len && raw_content.is_char_boundary(sent_content_len) {
                let d = &raw_content[sent_content_len..];
                if !d.is_empty() {
                    let _ = send_sse_event(
                        stream,
                        &json!({
                            "id": req_id,
                            "object": "chat.completion.chunk",
                            "created": created,
                            "model": model_id,
                            "choices": [{ "index": 0, "delta": { "content": d }, "finish_reason": Value::Null }]
                        }),
                    );
                }
            }
            let _ = send_sse_event(
                stream,
                &json!({
                    "id": req_id,
                    "object": "chat.completion.chunk",
                    "created": created,
                    "model": model_id,
                    "choices": [{ "index": 0, "delta": {}, "finish_reason": finish_reason }],
                    "usage": {
                        "prompt_tokens": prompt_tokens,
                        "completion_tokens": completion_tokens,
                        "total_tokens": prompt_tokens + completion_tokens,
                    },
                    "timings": timings,
                }),
            );
            send_sse_done(stream);
        }
    } else {
        let mut msg = serde_json::Map::new();
        msg.insert("role".to_string(), json!("assistant"));
        if !reasoning_content.is_empty() {
            msg.insert("reasoning_content".to_string(), json!(reasoning_content));
        }
        if has_tool_calls {
            let content_val = if clean_content.is_empty() {
                Value::Null
            } else {
                Value::String(clean_content)
            };
            msg.insert("content".to_string(), content_val);
            msg.insert("tool_calls".to_string(), Value::Array(tool_calls));
        } else {
            msg.insert("content".to_string(), json!(raw_content));
        }
        let resp = json!({
            "id": req_id,
            "object": "chat.completion",
            "created": created,
            "model": model_id,
            "choices": [{
                "index": 0,
                "message": Value::Object(msg),
                "finish_reason": finish_reason,
            }],
            "usage": {
                "prompt_tokens": prompt_tokens,
                "completion_tokens": completion_tokens,
                "total_tokens": prompt_tokens + completion_tokens,
            },
            "timings": timings,
        });
        send_response(stream, "200 OK", "application/json; charset=utf-8", resp.to_string().as_bytes());
    }
}

fn handle_completion(state: &mut ServerState, stream: &mut TcpStream, body: &[u8]) {
    let parsed: Value = match serde_json::from_slice(body) {
        Ok(v) => v,
        Err(e) => {
            let err = json!({ "error": { "message": format!("invalid json: {e}"), "type": "invalid_request_error" } });
            send_response(stream, "400 Bad Request", "application/json; charset=utf-8", err.to_string().as_bytes());
            return;
        }
    };
    let Some(prompt_str) = parsed.get("prompt").and_then(|v| v.as_str()) else {
        let err = json!({ "error": { "message": "missing prompt string", "type": "invalid_request_error" } });
        send_response(stream, "400 Bad Request", "application/json; charset=utf-8", err.to_string().as_bytes());
        return;
    };
    let n_probs = parsed
        .get("n_probs")
        .and_then(|v| v.as_u64())
        .unwrap_or(64)
        .clamp(1, 256) as usize;
    let prompt_ids: Vec<i32> = match state.tok.encode(prompt_str, false) {
        Ok(e) => e.get_ids().iter().map(|&x| x as i32).collect(),
        Err(e) => {
            let err = json!({ "error": { "message": format!("encode: {e}"), "type": "server_error" } });
            send_response(stream, "500 Internal Server Error", "application/json; charset=utf-8", err.to_string().as_bytes());
            return;
        }
    };
    if prompt_ids.is_empty() || prompt_ids.len() + 2 >= state.tgt.max_ctx {
        let err = json!({ "error": { "message": "prompt empty or exceeds context limit", "type": "invalid_request_error" } });
        send_response(stream, "400 Bad Request", "application/json; charset=utf-8", err.to_string().as_bytes());
        return;
    }

    let t0 = Instant::now();
    let _ = state.tgt.clear_kv();
    let _ = state.dft.clear_kv(&state.tgt);
    state.pos = 0;
    state.first_turn = true;
    state.cached_ids.clear();
    state.snap_pos = 0;

    let mut last_m = 1usize;
    let chunks: Vec<&[i32]> = prompt_ids.chunks(MAX_PREFILL_M).collect();
    for (ci, chunk) in chunks.iter().enumerate() {
        let is_last = ci + 1 == chunks.len();
        last_m = chunk.len();
        if let Err(e) = state
            .tgt
            .forward_prefill_with_loras(chunk, state.pos, false, is_last, &[])
        {
            let err = json!({ "error": { "message": e, "type": "server_error" } });
            send_response(stream, "500 Internal Server Error", "application/json; charset=utf-8", err.to_string().as_bytes());
            return;
        }
        state.pos += last_m as i32;
    }
    let vocab = spark_cuda::model::VOCAB;
    let mut row_b = vec![0u8; vocab * 4];
    if let Err(e) = state.tgt.ctx.dtoh_sync(&mut row_b, state.tgt.d_logits) {
        let err = json!({ "error": { "message": e, "type": "server_error" } });
        send_response(stream, "500 Internal Server Error", "application/json; charset=utf-8", err.to_string().as_bytes());
        return;
    }
    let logits: Vec<f32> = row_b
        .chunks_exact(4)
        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect();
    let mut max_l = f64::NEG_INFINITY;
    for &v in &logits {
        let vf = v as f64;
        if vf.is_finite() && vf > max_l {
            max_l = vf;
        }
    }
    let mut sum_exp = 0.0f64;
    for &v in &logits {
        let vf = v as f64;
        if vf.is_finite() {
            sum_exp += (vf - max_l).exp();
        }
    }
    let log_z = max_l + sum_exp.max(1e-30).ln();

    let mut top_idx: Vec<usize> = (0..logits.len()).collect();
    let k = n_probs.min(top_idx.len());
    top_idx.select_nth_unstable_by(k.saturating_sub(1), |&a, &b| {
        logits[b].partial_cmp(&logits[a]).unwrap_or(std::cmp::Ordering::Equal)
    });
    top_idx.truncate(k);
    top_idx.sort_by(|&a, &b| {
        logits[b].partial_cmp(&logits[a]).unwrap_or(std::cmp::Ordering::Equal)
    });

    let mut top_logprobs = Vec::with_capacity(k);
    let mut top1_tok = String::new();
    for (rank, &id) in top_idx.iter().enumerate() {
        let tok_str = state.tok.decode(&[id as u32], false).unwrap_or_default();
        if rank == 0 {
            top1_tok = tok_str.clone();
        }
        let lp = (logits[id] as f64) - log_z;
        top_logprobs.push(json!({
            "id": id,
            "token": tok_str,
            "logprob": lp,
        }));
    }
    state.requests += 1;
    state.last_prefill_ms = t0.elapsed().as_secs_f64() * 1000.0;
    state.last_prompt_tokens = prompt_ids.len();
    state.last_completion_tokens = 1;
    let resp = json!({
        "content": top1_tok,
        "model": state.model_id,
        "tokens_evaluated": prompt_ids.len(),
        "tokens_predicted": 1,
        "completion_probabilities": [{
            "content": top1_tok,
            "top_logprobs": top_logprobs,
        }],
        "timings": {
            "prompt_ms": state.last_prefill_ms,
            "prompt_n": prompt_ids.len(),
            "predicted_n": 1,
        },
    });
    send_response(stream, "200 OK", "application/json; charset=utf-8", resp.to_string().as_bytes());
}

fn prompt_ids_len_seed(seed: Option<&Value>) -> u64 {
    seed.and_then(|v| v.as_u64()).unwrap_or(0x5A17_9C3B_1F4E_8D29)
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let use_q4k = args.iter().any(|a| a == "--q4k");
    let use_from_q80 = args.iter().any(|a| a == "--from-q80");
    let use_w4a8 = args.iter().any(|a| a == "--w4a8");
    let use_approx_k64 = args.iter().any(|a| a == "--approx-k64");
    let use_fp16_kv = args.iter().any(|a| a == "--fp16-kv");
    let use_wht = args.iter().any(|a| a == "--wht");
    let weight_search = args.iter().any(|a| a == "--scale-search" || a == "--ss");
    let global_scale = args.iter().any(|a| a == "--global-scale" || a == "--gs");
    let port: u16 = args
        .windows(2)
        .find(|w| w[0] == "--port")
        .and_then(|w| w[1].parse().ok())
        .unwrap_or(8787);
    let max_ctx: usize = args
        .windows(2)
        .find(|w| w[0] == "--ctx")
        .and_then(|w| w[1].parse().ok())
        .unwrap_or(163840)
        .clamp(1024, 524288);

    let tok = Tokenizer::from_file(r"D:\kimi\spark-bench\models\Spark-X2.6-4B-HF\tokenizer.json")
        .map_err(|e| format!("tok load: {e}"))?;

    let t0 = Instant::now();
    let kv_tag = if use_fp16_kv { "FP16-KV" } else { "NVFP4-KV" };
    let wht_tag = if use_wht { "+RHT" } else { "" };
    let search_tag = if global_scale { "+GS" } else if weight_search { "+SS" } else { "" };
    let (model_id, short_mode, model_label, mut tgt) = if use_q4k {
        (
            "spark-x2.6-4b-q4k",
            "Q4_K_M 基线",
            "Q4_K_M (BF16 embd/head)".to_string(),
            SparkTargetEngine::load(r"D:\kimi\spark-bench\models\Spark-X2.6-4B-Q4_K_M.gguf", max_ctx)?,
        )
    } else if use_w4a8 {
        (
            "spark-x2.6-4b-nvfp4-w4a8-hybrid",
            "NVFP4 W4×A8 HYBRID",
            "NVFP4 W4xA8 HYBRID (Q8_1+k32_k10)".to_string(),
            SparkTargetEngine::load_nvfp4_mode_opts(
                r"D:\kimi\spark-bench\models\Spark-X2.6-4B-Q8_0.gguf",
                max_ctx,
                NvMode::W4A8,
                false,
            )?,
        )
    } else if use_approx_k64 {
        (
            "spark-x2.6-4b-nvfp4-w4a4-approx-k64",
            "NVFP4 W4×A4 APPROX",
            format!("NVFP4 W4xA4 APPROX (k64_k10, {kv_tag}{wht_tag}{search_tag})"),
            SparkTargetEngine::load_nvfp4_full_opts(
                r"D:\kimi\spark-bench\models\Spark-X2.6-4B-HF",
                max_ctx,
                NvMode::W4A4FastK64,
                false,
                !use_fp16_kv,
                use_wht,
                weight_search || global_scale,
                global_scale,
            )?,
        )
    } else if use_from_q80 {
        (
            "spark-x2.6-4b-nvfp4-w4a4-from-q80",
            "Strict NVFP4 W4×A4",
            format!("Strict NVFP4 W4xA4 (Q8_0->NVFP4, K=16, RNE, {kv_tag}{wht_tag}{search_tag})"),
            SparkTargetEngine::load_nvfp4_full_opts(
                r"D:\kimi\spark-bench\models\Spark-X2.6-4B-Q8_0.gguf",
                max_ctx,
                NvMode::W4A4ExactK16,
                false,
                !use_fp16_kv,
                use_wht,
                weight_search || global_scale,
                global_scale,
            )?,
        )
    } else {
        (
            "spark-x2.6-4b-nvfp4-w4a4",
            "Strict NVFP4 W4×A4",
            format!("Strict NVFP4 W4xA4 (BF16->NVFP4, K=16, RNE, gate+DSpark+KV=NVFP4, {kv_tag}{wht_tag}{search_tag})"),
            SparkTargetEngine::load_nvfp4_full_opts(
                r"D:\kimi\spark-bench\models\Spark-X2.6-4B-HF",
                max_ctx,
                NvMode::W4A4ExactK16,
                false,
                !use_fp16_kv,
                use_wht,
                weight_search || global_scale,
                global_scale,
            )?,
        )
    };
    let mut dft = DSparkDraftEngine::load(&tgt, r"D:\kimi\spark-bench\models\Spark-X2.6-4B-DSpark-Q4_0.gguf")?;
    tgt.clear_kv()?;
    dft.clear_kv(&tgt)?;
    tgt.embed_tokens(&[0, 1, 2, 3, 4, 5, 6, 7])?;
    tgt.capture_m8_verify_graph()?;
    dft.set_draft_inputs(&tgt, 0, 0)?;
    dft.capture_draft_graph(&tgt)?;
    tgt.clear_kv()?;
    dft.clear_kv(&tgt)?;

    // Sliding-window KV snapshot (31.2 MiB for NVFP4 KV vs 108 MiB for FP16 KV)
    let mut snap_kv = Vec::new();
    let mut snap_bytes = 0usize;
    let is_nv_kv = tgt.nv.as_ref().is_some_and(|nv| nv.use_nvfp4_kv);
    for (li, lw) in tgt.layers.iter().enumerate() {
        if lw.is_sliding {
            if is_nv_kv {
                let nl = &tgt.nv.as_ref().unwrap().layers[li];
                let (fp4_b, e4_b, gs_b) = (nl.kv_fp4_bytes, nl.kv_e4_bytes, nl.kv_gs_bytes);
                let skf = tgt.ctx.alloc(fp4_b)?;
                let ske = tgt.ctx.alloc(e4_b)?;
                let skg = tgt.ctx.alloc(gs_b)?;
                let svf = tgt.ctx.alloc(fp4_b)?;
                let sve = tgt.ctx.alloc(e4_b)?;
                let svg = tgt.ctx.alloc(gs_b)?;
                snap_bytes += (fp4_b + e4_b + gs_b) * 2;
                snap_kv.push(SnapEntry::NvFp4 { li, skf, ske, skg, svf, sve, svg, fp4_b, e4_b, gs_b });
            } else {
                let b = lw.cache_cap * 1024 * 2;
                let sk = tgt.ctx.alloc(b)?;
                let sv = tgt.ctx.alloc(b)?;
                snap_bytes += b * 2;
                snap_kv.push(SnapEntry::Fp16 { li, sk, sv, b });
            }
        }
    }

    let (free, total) = tgt.ctx.mem_info()?;
    println!(
        "READY http://127.0.0.1:{port} | {model_label} | ctx={max_ctx} | load={:.0} ms | w={:.2} GiB | kv={:.2} GiB | snap_kv={:.1} MiB | dspark_nvfp4={} | VRAM free={:.1}/{:.1} MiB",
        t0.elapsed().as_secs_f64() * 1000.0,
        tgt.total_weight_bytes as f64 / (1024.0 * 1024.0 * 1024.0),
        tgt.total_kv_bytes as f64 / (1024.0 * 1024.0 * 1024.0),
        snap_bytes as f64 / 1048576.0,
        dft.use_nvfp4,
        free as f64 / 1048576.0,
        total as f64 / 1048576.0,
    );
    let _ = std::io::stdout().flush();

    let mut state = ServerState {
        tgt,
        dft,
        tok,
        model_id: model_id.to_string(),
        model_label: model_label.to_string(),
        short_mode: short_mode.to_string(),
        pos: 0,
        first_turn: true,
        cached_ids: Vec::new(),
        snap_kv,
        snap_pos: 0,
        requests: 0,
        last_prefill_ms: 0.0,
        last_decode_tps: 0.0,
        last_prompt_tokens: 0,
        last_completion_tokens: 0,
        last_prefix_reused: 0,
        last_snap_hit: false,
        scale_search: weight_search,
        snap_bytes,
    };

    let listener = TcpListener::bind(("127.0.0.1", port))
        .map_err(|e| format!("bind 127.0.0.1:{port}: {e}"))?;

    for incoming in listener.incoming() {
        let mut stream = match incoming {
            Ok(s) => s,
            Err(_) => continue,
        };
        let _ = stream.set_nodelay(true);
        let (method, path, body) = match read_http_request(&mut stream) {
            Ok(r) => r,
            Err(_) => continue,
        };
        let route = path.split('?').next().unwrap_or(path.as_str());
        match (method.as_str(), route) {
            ("GET", "/") | ("GET", "/index.html") => {
                send_response(&mut stream, "200 OK", "text/html; charset=utf-8", INDEX_HTML.as_bytes());
            }
            ("GET", "/health") => {
                let (free, total) = state.tgt.ctx.mem_info().unwrap_or((0, 0));
                let payload = json!({
                    "status": "ok",
                    "model": state.model_id,
                    "mode": state.model_label,
                    "vram_free_mib": free as f64 / 1048576.0,
                    "vram_total_mib": total as f64 / 1048576.0,
                });
                send_response(&mut stream, "200 OK", "application/json; charset=utf-8", payload.to_string().as_bytes());
            }
            ("GET", "/v1/models") => {
                let payload = json!({
                    "object": "list",
                    "data": [{
                        "id": state.model_id,
                        "object": "model",
                        "created": unix_secs(),
                        "owned_by": "spark-cuda",
                        "context_window": state.tgt.max_ctx,
                    }]
                });
                send_response(&mut stream, "200 OK", "application/json; charset=utf-8", payload.to_string().as_bytes());
            }
            ("GET", "/api/status") => {
                let (free, total) = state.tgt.ctx.mem_info().unwrap_or((0, 0));
                let payload = json!({
                    "model_id": state.model_id,
                    "short_mode": state.short_mode,
                    "model_label": state.model_label,
                    "weight_gib": state.tgt.total_weight_bytes as f64 / (1024.0 * 1024.0 * 1024.0),
                    "kv_gib": state.tgt.total_kv_bytes as f64 / (1024.0 * 1024.0 * 1024.0),
                    "snap_kv_mib": state.snap_bytes as f64 / 1048576.0,
                    "draft_mb": state.dft.total_weight_bytes as f64 / 1e6,
                    "dspark_nvfp4": state.dft.use_nvfp4,
                    "scale_search": state.scale_search,
                    "vram_free_mib": free as f64 / 1048576.0,
                    "vram_total_mib": total as f64 / 1048576.0,
                    "ctx_pos": state.pos,
                    "max_ctx": state.tgt.max_ctx,
                    "requests": state.requests,
                    "last_prefill_ms": state.last_prefill_ms,
                    "last_decode_tps": state.last_decode_tps,
                    "last_prompt_tokens": state.last_prompt_tokens,
                    "last_completion_tokens": state.last_completion_tokens,
                    "last_prefix_reused": state.last_prefix_reused,
                    "last_snap_hit": state.last_snap_hit,
                });
                send_response(&mut stream, "200 OK", "application/json; charset=utf-8", payload.to_string().as_bytes());
            }
            ("POST", "/api/reset") => {
                let _ = state.tgt.clear_kv();
                let _ = state.dft.clear_kv(&state.tgt);
                state.pos = 0;
                state.first_turn = true;
                state.cached_ids.clear();
                state.snap_pos = 0;
                send_response(&mut stream, "200 OK", "application/json; charset=utf-8", br#"{"ok":true}"#);
            }
            ("POST", "/api/chat") => {
                handle_chat(&mut state, &mut stream, &body);
            }
            ("POST", "/completion") => {
                handle_completion(&mut state, &mut stream, &body);
            }
            ("POST", "/v1/chat/completions") => {
                handle_openai_chat(&mut state, &mut stream, &body);
            }
            ("OPTIONS", _) => {
                send_response(&mut stream, "204 No Content", "text/plain", b"");
            }
            _ => {
                send_response(&mut stream, "404 Not Found", "text/plain; charset=utf-8", b"Not Found");
            }
        }
    }
    Ok(())
}
