#!/usr/bin/env python3
# /// script
# requires-python = ">=3.10"
# dependencies = ["requests"]
# ///
"""双渠道网络检索质量对比 demo。

用法：
  ZHIPU_API_KEY=xxx BOCHA_API_KEY=xxx uv run scripts/search_compare.py

两个渠道用同一组查询词分别检索「网络喷子对喷」素材：
  - zhipu: GLM Coding Plan 专属 webSearchPrime MCP（https://open.bigmodel.cn/api/mcp/web_search_prime/mcp）
  - bocha: 博查 Web Search API（https://api.bochaai.com/v1/web-search）

再用同一个 LLM（智谱 coding plan chat 端点）+ 同一提示词，分别基于两个渠道的
素材写同一段「游戏守尸对骂」正文，输出到 scripts/search_compare_out/ 下，
供人工对比检索质量与成稿效果。
"""

import json
import os
import sys
from pathlib import Path

import requests

OUT_DIR = Path(__file__).parent / "search_compare_out"

# 两渠道共用的查询词（保证公平对比）
QUERIES = [
    "网络喷子 对喷 语录",
    "游戏里被守尸 对骂 经历",
    "网游 对骂 名场面 阴阳怪气",
    "喷子 骂人 连招 高低情商",
]

# 写作模型与端点（coding plan）
LLM_MODEL = os.environ.get("LLM_MODEL", "glm-4.6")
LLM_URL = "https://open.bigmodel.cn/api/coding/paas/v4/chat/completions"

WRITER_SYSTEM = (
    "你是网文作者，擅长写游戏题材，语言鲜活口语化。你会拿到一组从搜索引擎抓来的"
    "真实网络对喷素材。写作时吸收素材里真实的网络对骂语感（缩写、梗、阴阳怪气、"
    "连珠炮），但不要照抄素材原句。"
)

WRITER_TASK = """帮我写一段，男主在游戏里被一个满级号守尸了，两人对骂，500字左右。
要求：
- 对白为主，真实网络对喷味儿，火药味足；
- 只输出正文，不要标题和解释。"""


# ---------------------------------------------------------------- MCP 调用

MCP_URL = "https://open.bigmodel.cn/api/mcp/web_search_prime/mcp"


class McpClient:
    def __init__(self, url: str, api_key: str):
        self.url = url
        self.session = requests.Session()
        self.session.headers.update(
            {
                "Authorization": f"Bearer {api_key}",
                "Content-Type": "application/json",
                "Accept": "application/json, text/event-stream",
                "MCP-Protocol-Version": "2025-06-18",
            }
        )
        self.session_id = None
        self._id = 0

    def _post(self, payload: dict) -> dict | None:
        headers = {}
        if self.session_id:
            headers["Mcp-Session-Id"] = self.session_id
        resp = self.session.post(self.url, json=payload, headers=headers, timeout=60)
        sid = resp.headers.get("Mcp-Session-Id")
        if sid:
            self.session_id = sid
        if resp.status_code == 202 or not resp.content:
            return None
        resp.raise_for_status()
        return self._parse_body(resp)

    @staticmethod
    def _parse_body(resp: requests.Response) -> dict | None:
        """响应可能是纯 JSON，也可能是 SSE（data: 行），都兼容。"""
        ctype = resp.headers.get("Content-Type", "")
        if "text/event-stream" not in ctype:
            return resp.json()
        for line in reversed(resp.text.splitlines()):
            if line.startswith("data:"):
                data = line[5:].strip()
                if data and data != "[DONE]":
                    return json.loads(data)
        return None

    def initialize(self):
        self._id += 1
        resp = self._post(
            {
                "jsonrpc": "2.0",
                "id": self._id,
                "method": "initialize",
                "params": {
                    "protocolVersion": "2025-06-18",
                    "capabilities": {},
                    "clientInfo": {"name": "search-compare", "version": "0.1"},
                },
            }
        )
        if resp is None or "result" not in resp:
            raise RuntimeError(f"MCP initialize 失败: {json.dumps(resp, ensure_ascii=False) if resp else '空响应'}")
        self._post({"jsonrpc": "2.0", "method": "notifications/initialized"})

    def call_tool(self, tool: str, args: dict) -> str:
        self._id += 1
        resp = self._post(
            {
                "jsonrpc": "2.0",
                "id": self._id,
                "method": "tools/call",
                "params": {"name": tool, "arguments": args},
            }
        )
        if resp is None or "result" not in resp:
            raise RuntimeError(f"MCP tools/call 失败: {json.dumps(resp, ensure_ascii=False) if resp else '空响应'}")
        result = resp["result"]
        if result.get("isError"):
            raise RuntimeError(f"MCP 工具报错: {json.dumps(result, ensure_ascii=False)}")
        parts = result.get("content", [])
        return "\n".join(p.get("text", "") for p in parts if p.get("type") == "text")


def search_zhipu(query: str, api_key: str) -> tuple[str, list[str]]:
    """返回 (原始文本, url 列表)。"""
    client = McpClient(MCP_URL, api_key)
    client.initialize()
    text = client.call_tool("web_search_prime", {"search_query": query})
    urls = [line for line in text.splitlines() if line.strip().startswith(("http://", "https://"))]
    return text, urls


# ---------------------------------------------------------------- 博查调用

BOCHA_URL = "https://api.bochaai.com/v1/web-search"


def search_bocha(query: str, api_key: str) -> tuple[str, list[str]]:
    resp = requests.post(
        BOCHA_URL,
        headers={"Authorization": f"Bearer {api_key}", "Content-Type": "application/json"},
        json={"query": query, "count": 8, "summary": True},
        timeout=30,
    )
    resp.raise_for_status()
    payload = resp.json()
    pages = (payload.get("data") or {}).get("webPages") or {}
    values = pages.get("value") or []
    lines, urls = [], []
    for item in values:
        title = item.get("name", "")
        url = item.get("url", "")
        content = item.get("summary") or item.get("snippet") or ""
        lines.append(f"【{title}】 {content}\n{url}")
        urls.append(url)
    return "\n\n".join(lines), urls


# ---------------------------------------------------------------- 写作

def write_draft(material: str, api_key: str) -> str:
    resp = requests.post(
        LLM_URL,
        headers={"Authorization": f"Bearer {api_key}", "Content-Type": "application/json"},
        json={
            "model": LLM_MODEL,
            "temperature": 0.8,
            "max_tokens": 2048,
            "messages": [
                {"role": "system", "content": WRITER_SYSTEM},
                {"role": "user", "content": f"# 检索素材\n\n{material}\n\n# 任务\n\n{WRITER_TASK}"},
            ],
        },
        timeout=180,
    )
    resp.raise_for_status()
    data = resp.json()
    choice = data["choices"][0]
    content = choice["message"]["content"] or ""
    print(
        f"[debug] finish_reason={choice.get('finish_reason')} "
        f"content_len={len(content)} usage={data.get('usage')}"
    )
    return content


def material_from(raw: str) -> str:
    """把渠道原始返回压成统一素材块（每渠道上限 ~4000 字，避免撑爆提示词）。"""
    return raw[:4000]


def run_channel(name: str, search_fn, api_key: str, llm_key: str):
    print(f"\n===== 渠道：{name} =====")
    report = [f"# {name} 检索原始结果\n"]
    materials = []
    for q in QUERIES:
        print(f"[{name}] 检索: {q}")
        raw, urls = search_fn(q, api_key)
        report.append(f"\n## 查询：{q}\n\n```\n{raw[:6000]}\n```\n")
        print(f"[{name}] 返回 {len(raw)} 字符, {len(urls)} 个链接")
        materials.append(f"查询「{q}」结果：\n{material_from(raw)}")

    report_path = OUT_DIR / f"{name}_search.md"
    report_path.write_text("\n".join(report), encoding="utf-8")

    print(f"[{name}] 调用 {LLM_MODEL} 写作…")
    draft = write_draft("\n\n---\n\n".join(materials), llm_key)
    draft_path = OUT_DIR / f"{name}_draft.md"
    draft_path.write_text(draft, encoding="utf-8")
    print(f"[{name}] 完成：{draft_path}")


def main():
    zhipu_key = os.environ.get("ZHIPU_API_KEY")
    bocha_key = os.environ.get("BOCHA_API_KEY")
    if not zhipu_key:
        sys.exit("缺少 ZHIPU_API_KEY（智谱 coding plan key）")
    if not bocha_key:
        sys.exit("缺少 BOCHA_API_KEY（博查 key）")

    OUT_DIR.mkdir(parents=True, exist_ok=True)
    only = sys.argv[1] if len(sys.argv) > 1 else None  # 可选：zhipu / bocha
    channels = [
        ("zhipu", search_zhipu, zhipu_key),
        ("bocha", search_bocha, bocha_key),
    ]
    for name, search_fn, key in channels:
        if only and name != only:
            continue
        try:
            run_channel(name, search_fn, key, zhipu_key)
        except Exception as exc:  # 单渠道失败不影响另一渠道
            print(f"[{name}] 失败：{exc}")

    print("\n输出目录：", OUT_DIR)
    for f in sorted(OUT_DIR.glob("*.md")):
        print("  -", f)


if __name__ == "__main__":
    main()
