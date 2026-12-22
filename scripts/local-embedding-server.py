# /// script
# requires-python = ">=3.11"
# dependencies = ["numpy", "openvino>=2025", "tokenizers"]
# ///
"""Serve a local sentence-embedding model as an OpenAI-compatible /v1/embeddings endpoint.

Examples:
  uv run scripts/local-embedding-server.py --model-dir ~/.models/bekko-embedding-v1-a8m --device NPU --port 8080
  uv run scripts/local-embedding-server.py --model-dir ~/.models/bge-small-zh --pooling cls --port 8080

The model directory must contain tokenizer.json plus either openvino/openvino_model.xml
(and its .bin) or model.onnx. Pooling defaults to auto: cls when the model consumes
token_type_ids, otherwise mean.
"""

from __future__ import annotations

import argparse
import json
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

import numpy as np
import openvino as ov
from tokenizers import Tokenizer


def find_model_file(model_dir: Path, requested: str | None) -> Path:
    if requested:
        candidate = model_dir / requested
        if not candidate.exists():
            raise FileNotFoundError(f'model file not found: {candidate}')
        return candidate
    for relative in ('openvino/openvino_model.xml', 'model.onnx'):
        candidate = model_dir / relative
        if candidate.exists():
            return candidate
    raise FileNotFoundError(
        f'no model found in {model_dir}; expected openvino/openvino_model.xml or model.onnx'
    )


def resolve_pooling(model_dir: Path, requested: str, input_names: list[str]) -> str:
    if requested != 'auto':
        return requested
    pooling_config = model_dir / '1_Pooling' / 'config.json'
    if pooling_config.exists():
        data = json.loads(pooling_config.read_text(encoding='utf-8'))
        if data.get('pooling_mode_cls_token'):
            return 'cls'
        if data.get('pooling_mode_mean_tokens'):
            return 'mean'
    return 'cls' if 'token_type_ids' in input_names else 'mean'


def load_tokenizer(model_dir: Path, max_length: int) -> Tokenizer:
    tokenizer_path = model_dir / 'tokenizer.json'
    if not tokenizer_path.exists():
        raise FileNotFoundError(f'tokenizer.json not found in {model_dir}')
    tokenizer = Tokenizer.from_file(str(tokenizer_path))
    config_path = model_dir / 'tokenizer_config.json'
    config = json.loads(config_path.read_text(encoding='utf-8')) if config_path.exists() else {}
    pad_token = config.get('pad_token')
    if not pad_token:
        for candidate in ('<pad>', '[PAD]', tokenizer.id_to_token(0) or ''):
            if candidate and tokenizer.token_to_id(candidate) is not None:
                pad_token = candidate
                break
    pad_token = pad_token or '<pad>'
    pad_id = config.get('pad_token_id')
    if pad_id is None:
        pad_id = tokenizer.token_to_id(pad_token)
    if pad_id is None:
        pad_id = 0
    tokenizer.enable_truncation(max_length=max_length)
    tokenizer.enable_padding(pad_id=pad_id, pad_token=pad_token, length=max_length)
    return tokenizer


class EmbeddingEngine:
    def __init__(self, args: argparse.Namespace) -> None:
        model_dir = Path(args.model_dir).expanduser().resolve()
        self.model_dir = model_dir
        self.tokenizer = load_tokenizer(model_dir, args.max_length)
        model_path = find_model_file(model_dir, args.model_file)
        core = ov.Core()
        model = core.read_model(str(model_path))
        self.input_names = [port.get_any_name() for port in model.inputs]
        model.reshape({name: [1, args.max_length] for name in self.input_names})
        config: dict[str, str] = {}
        precision = args.precision
        if precision == 'auto':
            precision = 'f16' if args.device.upper().startswith('NPU') else 'f32'
        if precision == 'f16':
            config['INFERENCE_PRECISION_HINT'] = 'f16'
        started = time.perf_counter()
        self.compiled = core.compile_model(model, args.device, config)
        self.compile_ms = (time.perf_counter() - started) * 1000
        self.infer_request = self.compiled.create_infer_request()
        self.pooling = resolve_pooling(model_dir, args.pooling, self.input_names)
        output = self.compiled.output(0)
        self.output_name = output.get_any_name() if hasattr(output, 'get_any_name') else ''
        self.device = args.device
        self.precision = precision
        self.lock = threading.Lock()
        probe = self.embed('hello')
        self.dimension = len(probe)

    def embed(self, text: str) -> list[float]:
        encoded = self.tokenizer.encode(str(text))
        feeds = {
            'input_ids': np.asarray([encoded.ids], dtype=np.int64),
            'attention_mask': np.asarray([encoded.attention_mask], dtype=np.int64),
        }
        if 'token_type_ids' in self.input_names:
            feeds['token_type_ids'] = np.asarray([encoded.type_ids], dtype=np.int64)
        with self.lock:
            result = self.infer_request.infer(feeds)
        hidden = np.asarray(result[self.compiled.output(0)], dtype=np.float32)
        if self.pooling == 'cls':
            pooled = hidden[0, 0, :]
        else:
            mask = feeds['attention_mask'][0].astype(np.float32)
            pooled = (hidden[0] * mask[:, None]).sum(axis=0) / max(float(mask.sum()), 1e-12)
        norm = float(np.linalg.norm(pooled))
        return (pooled / max(norm, 1e-12)).tolist()


def build_handler(engine: EmbeddingEngine):
    class Handler(BaseHTTPRequestHandler):
        protocol_version = 'HTTP/1.1'

        def send_json(self, status: int, payload: dict) -> None:
            data = json.dumps(payload).encode('utf-8')
            self.send_response(status)
            self.send_header('content-type', 'application/json')
            self.send_header('content-length', str(len(data)))
            self.end_headers()
            self.wfile.write(data)

        def do_GET(self) -> None:
            if self.path in ('/health', '/v1/models'):
                self.send_json(
                    200,
                    {
                        'status': 'ok',
                        'object': 'list',
                        'data': [
                            {
                                'id': engine.model_dir.name,
                                'object': 'model',
                                'owned_by': 'local',
                            }
                        ],
                        'device': engine.device,
                        'precision': engine.precision,
                        'pooling': engine.pooling,
                        'dimension': engine.dimension,
                        'max_length': engine.tokenizer.padding['length'] if engine.tokenizer.padding else None,
                        'compile_ms': round(engine.compile_ms, 1),
                    },
                )
                return
            self.send_json(404, {'error': 'not found'})

        def do_POST(self) -> None:
            if self.path.rstrip('/') not in ('/v1/embeddings', '/embeddings'):
                self.send_json(404, {'error': 'not found'})
                return
            try:
                length = int(self.headers.get('content-length', '0'))
                body = json.loads(self.rfile.read(length) or b'{}')
                inputs = body.get('input', [])
                if isinstance(inputs, str):
                    inputs = [inputs]
                if not isinstance(inputs, list) or not inputs:
                    raise ValueError('input must be a non-empty string or list of strings')
                vectors = [engine.embed(text) for text in inputs]
                self.send_json(
                    200,
                    {
                        'object': 'list',
                        'model': body.get('model') or engine.model_dir.name,
                        'data': [
                            {'object': 'embedding', 'index': index, 'embedding': vector}
                            for index, vector in enumerate(vectors)
                        ],
                        'usage': {'prompt_tokens': 0, 'total_tokens': 0},
                    },
                )
            except Exception as error:
                self.send_json(400, {'error': {'message': str(error), 'type': 'invalid_request_error'}})

        def log_message(self, *args) -> None:
            return

    return Handler


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('--model-dir', required=True, help='directory containing tokenizer.json and the model file')
    parser.add_argument('--model-file', help='model file relative to --model-dir (auto-detected by default)')
    parser.add_argument('--pooling', choices=('auto', 'mean', 'cls'), default='auto')
    parser.add_argument('--device', default='CPU', help='OpenVINO device, for example CPU, GPU.0, or NPU')
    parser.add_argument('--precision', choices=('auto', 'f32', 'f16'), default='auto')
    parser.add_argument('--max-length', type=int, default=128)
    parser.add_argument('--host', default='127.0.0.1')
    parser.add_argument('--port', type=int, default=8080)
    args = parser.parse_args()
    try:
        engine = EmbeddingEngine(args)
    except Exception as error:
        print(f'error: {error}', file=sys.stderr)
        sys.exit(1)
    server = ThreadingHTTPServer((args.host, args.port), build_handler(engine))
    server.daemon_threads = True
    print(
        f'local embedding server ready at http://{args.host}:{args.port}/v1 '
        f'(model={engine.model_dir.name} device={engine.device} precision={engine.precision} '
        f'pooling={engine.pooling} dim={engine.dimension} compile={engine.compile_ms:.0f}ms)',
        flush=True,
    )
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass
    finally:
        server.server_close()


if __name__ == '__main__':
    main()
