import argparse
import json
import math
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

import numpy as np
import openvino as ov
from tokenizers import Tokenizer


class StaticOvRunner:
    def __init__(self, core: ov.Core, onnx_path: Path, tok_path: Path, device: str, seq_len: int, cache_dir: Path):
        self.device = device
        self.seq_len = seq_len
        self.tok = Tokenizer.from_file(str(tok_path))
        model = core.read_model(str(onnx_path))
        self.input_names = [inp.get_any_name() for inp in model.inputs]
        self.need_type_ids = "token_type_ids" in self.input_names
        model.reshape({name: [1, seq_len] for name in self.input_names})
        cfg = {"CACHE_DIR": str(cache_dir)} if device in ("NPU", "GPU", "GPU.0") else {}
        t0 = time.time()
        self.compiled = core.compile_model(model, device, cfg)
        self.compile_s = round(time.time() - t0, 2)
        self.req = self.compiled.create_infer_request()
        self.lock = threading.Lock()
        self.calls = 0

    def _encode_one(
        self,
        text_a: str,
        text_b: str | None = None,
        preserve_head_tail: bool = False,
    ) -> dict[str, np.ndarray]:
        enc = self.tok.encode(text_a, text_b) if text_b is not None else self.tok.encode(text_a)
        raw_ids = list(enc.ids)
        raw_mask = list(enc.attention_mask)
        raw_tids = list(enc.type_ids)
        if len(raw_ids) > self.seq_len:
            if preserve_head_tail and self.seq_len >= 4:
                head = self.seq_len // 2
                tail = self.seq_len - head
                ids = raw_ids[:head] + raw_ids[-tail:]
                mask = raw_mask[:head] + raw_mask[-tail:]
                tids = raw_tids[:head] + raw_tids[-tail:]
            else:
                keep = self.seq_len - 1
                ids = raw_ids[:keep] + [raw_ids[-1]]
                mask = raw_mask[:keep] + [raw_mask[-1]]
                tids = raw_tids[:keep] + [raw_tids[-1]]
        else:
            ids = raw_ids
            mask = raw_mask
            tids = raw_tids
        pad_n = self.seq_len - len(ids)
        if pad_n > 0:
            ids += [0] * pad_n
            mask += [0] * pad_n
            tids += [0] * pad_n
        feed = {
            "input_ids": np.array([ids], dtype=np.int64),
            "attention_mask": np.array([mask], dtype=np.int64),
        }
        if self.need_type_ids:
            feed["token_type_ids"] = np.array([tids], dtype=np.int64)
        return feed

    def embed_batch(self, texts: list[str]) -> list[list[float]]:
        vectors: list[list[float]] = []
        with self.lock:
            for text in texts:
                feed = self._encode_one(text)
                self.req.infer(feed)
                raw = self.req.get_output_tensor(0).data
                # Handle both [1, seq, dim] (CLS pooling) and [1, dim]
                vec = raw[0, 0, :] if raw.ndim == 3 else raw[0, :]
                v = np.asarray(vec, dtype=np.float32)
                norm = float(np.linalg.norm(v))
                if norm > 1e-12:
                    v = v / norm
                vectors.append(v.tolist())
                self.calls += 1
        return vectors

    def score_pairs(self, query: str, documents: list[str]) -> list[float]:
        scores: list[float] = []
        with self.lock:
            for doc in documents:
                feed = self._encode_one(query, doc)
                self.req.infer(feed)
                logit = float(np.asarray(self.req.get_output_tensor(0).data).reshape(-1)[0])
                logit = max(-40.0, min(40.0, logit))
                scores.append(1.0 / (1.0 + math.exp(-logit)))
                self.calls += 1
        return scores

    def predict_4head(self, text: str) -> dict:
        with self.lock:
            feed = self._encode_one(text, preserve_head_tail=True)
            self.req.infer(feed)
            lg = np.asarray(self.req.get_output_tensor(0).data).reshape(-1).astype(np.float64)
            self.calls += 1

        def sm(vals: np.ndarray) -> list[float]:
            m = float(np.max(vals))
            es = np.exp(vals - m)
            s = float(np.sum(es))
            return [float(x / s) for x in es]

        p_risk = sm(lg[0:2])
        p_sup = sm(lg[2:4])
        p_loop = sm(lg[4:6])
        p_route = sm(lg[6:10])
        letters = ["A", "B", "C", "D"]
        best_r = int(np.argmax(p_route))
        return {
            "riskProb": round(p_risk[1], 5),
            "risky": p_risk[1] >= p_risk[0],
            "supersedeProb": round(p_sup[1], 5),
            "loopProb": round(p_loop[1], 5),
            "route": letters[best_r],
            "routeProbs": {letters[i]: round(p_route[i], 5) for i in range(4)},
        }

    def execution_devices(self) -> list[str]:
        try:
            devs = self.compiled.get_property("EXECUTION_DEVICES")
            return list(devs) if isinstance(devs, (list, tuple)) else [str(devs)]
        except Exception:
            return [self.device]


def make_handler(state: dict):
    class Handler(BaseHTTPRequestHandler):
        def log_message(self, _fmt, *_args):
            return

        def _send_json(self, status: int, payload: dict):
            body = json.dumps(payload, ensure_ascii=False).encode("utf-8")
            self.send_response(status)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def _read_json(self) -> dict:
            length = int(self.headers.get("Content-Length", "0"))
            raw = self.rfile.read(length) if length > 0 else b"{}"
            return json.loads(raw.decode("utf-8"))

        def do_GET(self):
            if self.path == "/health":
                embed: StaticOvRunner = state["embed"]
                rerank: StaticOvRunner = state["rerank"]
                risk_gate: StaticOvRunner | None = state.get("risk_gate")
                self._send_json(200, {
                    "status": "ok",
                    "device": state["device"],
                    "precision": "fp16",
                    "seqLen": state["seq_len"],
                    "embedCalls": embed.calls,
                    "rerankCalls": rerank.calls,
                    "riskGateCalls": risk_gate.calls if risk_gate is not None else 0,
                    "embedCompileS": embed.compile_s,
                    "rerankCompileS": rerank.compile_s,
                    "riskGateCompileS": risk_gate.compile_s if risk_gate is not None else None,
                    "executionDevices": {
                        "embed": embed.execution_devices(),
                        "rerank": rerank.execution_devices(),
                        "riskGate": risk_gate.execution_devices() if risk_gate is not None else [],
                    },
                })
                return
            self._send_json(404, {"error": "not found"})

        def do_POST(self):
            t0 = time.perf_counter()
            if self.path == "/v1/embeddings":
                try:
                    req = self._read_json()
                    raw_input = req.get("input", [])
                    texts = [raw_input] if isinstance(raw_input, str) else [str(x) for x in raw_input]
                    vectors = state["embed"].embed_batch(texts)
                    self._send_json(200, {
                        "object": "list",
                        "model": req.get("model", "bge-small-zh-v1.5-fp16"),
                        "data": [
                            {"object": "embedding", "index": i, "embedding": vec}
                            for i, vec in enumerate(vectors)
                        ],
                        "elapsed_ms": round((time.perf_counter() - t0) * 1000.0, 2),
                    })
                except Exception as exc:
                    self._send_json(400, {"error": str(exc)})
                return
            if self.path == "/v1/rerank":
                try:
                    req = self._read_json()
                    query = str(req.get("query", ""))
                    docs = [str(x) for x in req.get("documents", [])]
                    scores = state["rerank"].score_pairs(query, docs)
                    self._send_json(200, {
                        "model": "bge-reranker-base-fp16",
                        "device": state["device"],
                        "scores": [{"index": i, "score": s} for i, s in enumerate(scores)],
                        "elapsed_ms": round((time.perf_counter() - t0) * 1000.0, 2),
                    })
                except Exception as exc:
                    self._send_json(400, {"error": str(exc)})
                return
            if self.path == "/v1/risk-gate":
                risk_gate: StaticOvRunner | None = state.get("risk_gate")
                if risk_gate is None:
                    self._send_json(503, {"error": "risk-gate model not loaded"})
                    return
                try:
                    req = self._read_json()
                    text = str(req.get("text", ""))
                    out = risk_gate.predict_4head(text)
                    out["device"] = state["device"]
                    out["executionDevices"] = risk_gate.execution_devices()
                    out["elapsed_ms"] = round((time.perf_counter() - t0) * 1000.0, 2)
                    self._send_json(200, out)
                except Exception as exc:
                    self._send_json(400, {"error": str(exc)})
                return
            self._send_json(404, {"error": "not found"})

    return Handler


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--port", type=int, default=8091)
    parser.add_argument("--device", default="NPU")
    parser.add_argument("--seq-len", type=int, default=128)
    parser.add_argument("--embed-dir", default=r"D:\kimi\spark-bench\npu-models\bge-small-zh")
    parser.add_argument("--rerank-dir", default=r"D:\kimi\spark-bench\npu-models\bge-reranker-base")
    parser.add_argument("--risk-gate-dir", default=r"D:\kimi\spark-bench\npu-models\mode-a-4head-v8")
    parser.add_argument("--risk-gate-seq-len", type=int, default=256)
    parser.add_argument("--cache-dir", default=r"D:\kimi\spark-bench\npu-cache")
    args = parser.parse_args()

    cache_dir = Path(args.cache_dir)
    cache_dir.mkdir(parents=True, exist_ok=True)
    core = ov.Core()
    if args.device not in core.available_devices:
        raise RuntimeError(f"Requested device '{args.device}' not in {core.available_devices}")

    print(f"Loading FP16 embedding, reranker & risk-gate on OpenVINO device={args.device} (seq_len={args.seq_len})...", flush=True)
    embed_dir = Path(args.embed_dir)
    rerank_dir = Path(args.rerank_dir)
    embed = StaticOvRunner(core, embed_dir / "model_fp16.onnx", embed_dir / "tokenizer.json", args.device, args.seq_len, cache_dir)
    rerank = StaticOvRunner(core, rerank_dir / "model_fp16.onnx", rerank_dir / "tokenizer.json", args.device, args.seq_len, cache_dir)
    risk_gate_onnx = Path(args.risk_gate_dir) / "model_fp32.onnx"
    risk_gate = None
    if risk_gate_onnx.exists():
        risk_gate = StaticOvRunner(
            core, risk_gate_onnx, Path(args.risk_gate_dir) / "tokenizer.json", args.device, args.risk_gate_seq_len, cache_dir
        )
        risk_gate.predict_4head("warmup")
    embed.embed_batch(["warmup"])
    rerank.score_pairs("warmup", ["warmup"])

    state = {"device": args.device, "seq_len": args.seq_len, "embed": embed, "rerank": rerank, "risk_gate": risk_gate}
    srv = ThreadingHTTPServer((args.host, args.port), make_handler(state))
    print(
        f"npu-memory-server listening on http://{args.host}:{args.port} "
        f"(device={args.device}, embedCompile={embed.compile_s}s, rerankCompile={rerank.compile_s}s, "
        f"riskGateCompile={risk_gate.compile_s if risk_gate else None}s)",
        flush=True,
    )
    try:
        srv.serve_forever()
    except KeyboardInterrupt:
        pass
    finally:
        srv.server_close()


if __name__ == "__main__":
    main()
