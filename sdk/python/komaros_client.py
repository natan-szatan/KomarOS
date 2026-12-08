"""Minimal KomarOS client (standard library only).

Usage:
    from komaros_client import KomarOS
    client = KomarOS("http://127.0.0.1:8080", token="kms_…")
    print(client.chat([{"role": "user", "content": "hello"}]))
    for piece in client.chat_stream([{"role": "user", "content": "hello"}]):
        print(piece, end="", flush=True)
"""

from __future__ import annotations

import json
import time
import urllib.error
import urllib.request
from typing import Any, Dict, Iterable, Iterator, List, Optional


class KomarOSError(RuntimeError):
    def __init__(self, status: int, message: str, code: str = "") -> None:
        super().__init__(f"HTTP {status}: {message}")
        self.status = status
        self.code = code


class KomarOS:
    def __init__(self, base_url: str = "http://127.0.0.1:8080", token: Optional[str] = None) -> None:
        self.base_url = base_url.rstrip("/")
        self.token = token

    # ------------------------------------------------------------------ http
    def _request(self, method: str, path: str, payload: Optional[dict] = None) -> Any:
        data = json.dumps(payload).encode("utf-8") if payload is not None else None
        request = urllib.request.Request(self.base_url + path, data=data, method=method)
        request.add_header("Content-Type", "application/json")
        if self.token:
            request.add_header("Authorization", f"Bearer {self.token}")
        try:
            with urllib.request.urlopen(request, timeout=900) as response:
                body = response.read().decode("utf-8")
                return json.loads(body) if body else {}
        except urllib.error.HTTPError as exc:
            body = exc.read().decode("utf-8", "replace")
            try:
                error = json.loads(body)["error"]
                raise KomarOSError(exc.code, error.get("message", body), error.get("code", "")) from None
            except (KeyError, json.JSONDecodeError):
                raise KomarOSError(exc.code, body) from None

    def _stream(self, path: str, payload: dict) -> Iterator[dict]:
        request = urllib.request.Request(
            self.base_url + path,
            data=json.dumps(payload).encode("utf-8"),
            method="POST",
        )
        request.add_header("Content-Type", "application/json")
        request.add_header("Accept", "text/event-stream")
        if self.token:
            request.add_header("Authorization", f"Bearer {self.token}")
        with urllib.request.urlopen(request, timeout=900) as response:
            for raw in response:
                line = raw.decode("utf-8", "replace").strip()
                if not line.startswith("data: "):
                    continue
                data = line[6:]
                if data == "[DONE]":
                    return
                try:
                    yield json.loads(data)
                except json.JSONDecodeError:
                    continue

    # ------------------------------------------------------------------ api
    def health(self) -> dict:
        return self._request("GET", "/healthz")

    def login(self, username: str, password: str) -> str:
        result = self._request("POST", "/api/auth/login", {"username": username, "password": password})
        self.token = result["token"]
        return self.token

    def models(self) -> List[dict]:
        return self._request("GET", "/v1/models")["data"]

    def chat(self, messages: List[dict], model: Optional[str] = None, **options: Any) -> str:
        payload = {"messages": messages, "stream": False, **options}
        if model:
            payload["model"] = model
        result = self._request("POST", "/v1/chat/completions", payload)
        return result["choices"][0]["message"]["content"]

    def chat_stream(self, messages: List[dict], model: Optional[str] = None, **options: Any) -> Iterator[str]:
        payload = {"messages": messages, "stream": True, **options}
        if model:
            payload["model"] = model
        for chunk in self._stream("/v1/chat/completions", payload):
            choice = (chunk.get("choices") or [{}])[0]
            piece = (choice.get("delta") or {}).get("content")
            if piece:
                yield piece

    def run_agent(self, task: str, **options: Any) -> str:
        payload = {"task": task, **options}
        return self._request("POST", "/v1/agents/run", payload)["job"]

    def job(self, job_id: str) -> dict:
        return self._request("GET", f"/v1/jobs/{job_id}")

    def wait_job(self, job_id: str, timeout: float = 900.0, interval: float = 1.0) -> dict:
        deadline = time.time() + timeout
        while time.time() < deadline:
            job = self.job(job_id)
            if job["job"]["status"] in {"done", "failed", "cancelled"}:
                return job
            time.sleep(interval)
        raise TimeoutError(f"job {job_id} did not finish in {timeout}s")

    def tools(self) -> List[dict]:
        return self._request("GET", "/v1/tools")["tools"]

    def execute_tool(self, tool: str, args: Optional[list] = None, level: str = "USER", confirm: bool = False) -> dict:
        return self._request(
            "POST",
            "/v1/tools/execute",
            {"tool": tool, "args": args or [], "level": level, "confirm": confirm},
        )["result"]

    def map_repository(self, path: str) -> dict:
        return self._request("POST", "/api/code/map", {"path": path})

    def remember(self, key: str, content: str, scope: str = "long", tags: Optional[str] = None) -> dict:
        return self._request("POST", "/api/memory", {"scope": scope, "key": key, "content": content, "tags": tags})

    def search_memory(self, query: str, scope: str = "long") -> List[dict]:
        from urllib.parse import quote

        return self._request("GET", f"/api/memory?scope={quote(scope)}&q={quote(query)}")["items"]
