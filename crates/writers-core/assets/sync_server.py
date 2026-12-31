#!/usr/bin/env python3
"""writers.db 哑文件柜服务器：GET/PUT + token 校验 + If-Match CAS + 快照轮转。仅标准库。

启动：SYNC_PORT=8787 SYNC_TOKEN=<token> SYNC_DB=/path/writers.db python3 sync_server.py
协议：GET /writers.db -> 文件 + ETag(内容 sha256)；PUT /writers.db -> 校验 token + If-Match
     （不匹配 409），写 tmp + rename 原子替换，覆盖前保留最近 5 份快照，限 50MB。
"""

import hashlib
import os
import shutil
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

PORT = int(os.environ.get("SYNC_PORT", "8787"))
TOKEN = os.environ.get("SYNC_TOKEN", "change-me")
DB = os.environ.get("SYNC_DB", os.path.abspath("writers.db"))
SNAPSHOT_DIR = DB + ".snapshots"
KEEP_SNAPSHOTS = 5
MAX_BYTES = 50 * 1024 * 1024


def etag_of(path: str) -> str:
    digest = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            digest.update(chunk)
    return '"' + digest.hexdigest() + '"'


class Handler(BaseHTTPRequestHandler):
    def _reject(self, code: int) -> None:
        self.send_error(code)

    def do_GET(self) -> None:
        if self.path != "/writers.db":
            return self._reject(404)
        if self.headers.get("X-Auth-Token") != TOKEN:
            return self._reject(401)
        if not os.path.isfile(DB):
            return self._reject(404)
        if self.headers.get("X-Auth-Token") != TOKEN:
            return self._reject(401)
        with open(DB, "rb") as f:
            body = f.read()
        self.send_response(200)
        self.send_header("ETag", etag_of(DB))
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_PUT(self) -> None:
        if self.path != "/writers.db":
            return self._reject(404)
        length = int(self.headers.get("Content-Length") or 0)
        # 先读完请求体再校验/拒绝：提前关连接会让客户端在写 body 时拿到传输错误而非状态码。
        body = self.rfile.read(length) if 0 < length <= MAX_BYTES else None
        if self.headers.get("X-Auth-Token") != TOKEN:
            return self._reject(401)
        if body is None:
            return self._reject(413)
        if os.path.isfile(DB) and self.headers.get("If-Match") != etag_of(DB):
            return self._reject(409)  # 另一台设备刚传过，客户端需重走下载合并
        tmp = DB + ".tmp"
        with open(tmp, "wb") as f:
            f.write(body)
        if os.path.isfile(DB):
            os.makedirs(SNAPSHOT_DIR, exist_ok=True)
            name = f"{DB.split('/')[-1].rsplit('.', 1)[0]}-{int(time.time() * 1000):014d}.db"
            shutil.copy2(DB, os.path.join(SNAPSHOT_DIR, name))
            snaps = sorted(os.listdir(SNAPSHOT_DIR))
            while len(snaps) > KEEP_SNAPSHOTS:
                os.remove(os.path.join(SNAPSHOT_DIR, snaps.pop(0)))
        os.replace(tmp, DB)
        self.send_response(200)
        self.end_headers()

    def log_message(self, format: str, *args) -> None:  # 静默默认访问日志
        pass


if __name__ == "__main__":
    ThreadingHTTPServer(("0.0.0.0", PORT), Handler).serve_forever()
