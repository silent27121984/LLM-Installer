"""WSL entry point. Keep both ends on loopback, including on WSL with NAT."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer


ROOT = Path.home() / ".local/share/qwen4"
VENV = ROOT / "freehand"
PROFILE = ROOT / "freehand-profile"
CURL = "/mnt/c/Windows/System32/curl.exe"


def executable():
    for candidate in (VENV / "bin/freehand", shutil.which("freehand"),
                      Path.home() / ".local/bin/freehand"):
        if candidate and os.access(candidate, os.X_OK):
            return candidate
    return None


def install():
    if not executable():
        subprocess.run([sys.executable, "-m", "venv", VENV], check=True)
        subprocess.run(
            [VENV / "bin/python", "-m", "pip", "install", "--no-input",
             "--disable-pip-version-check", "freehand-ai==0.1.5"], check=True,
        )
    subprocess.run([executable(), "--version"], check=True)


def command(settings, endpoint):
    return [CURL, "-q", "--silent", "--show-error", "--no-buffer", "--noproxy", "*",
            "--connect-timeout", "5", "--max-time", "1800", settings["base"] + endpoint]


class Bridge(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_GET(self):
        if self.path != "/v1/models":
            self.send_error(404)
            return
        self.forward("/models")

    def do_POST(self):
        if self.path != "/v1/chat/completions":
            self.send_error(404)
            return
        self.forward("/chat/completions")

    def forward(self, endpoint):
        args = command(self.server.settings, endpoint) + ["--include"]
        if self.command == "POST":
            args.extend(["-H", "Content-Type: application/json", "-H", "Expect:", "--data-binary", "@-"])
        with subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                              stderr=subprocess.DEVNULL) as child:
            try:
                with child.stdin:
                    if self.command == "POST":
                        raw = self.rfile.read(int(self.headers.get("Content-Length", "0")))
                        prompt = self.server.settings.get("skill_text")
                        if prompt:
                            payload = json.loads(raw)
                            if payload.get("model") == self.server.settings["model"]:
                                messages = payload["messages"]
                                if messages and messages[0].get("role") == "system" and isinstance(messages[0].get("content"), str):
                                    messages[0]["content"] += "\n" + prompt
                                else:
                                    messages.insert(0, {"role": "system", "content": prompt})
                                raw = json.dumps(payload).encode("utf-8")
                        child.stdin.write(raw)
                status = child.stdout.readline().split()
                if len(status) < 2 or not status[1].isdigit():
                    self.send_error(502, "Local model unavailable")
                    return
                self.send_response(int(status[1]))
                for line in iter(child.stdout.readline, b""):
                    if not line.strip():
                        break
                    key, _, value = line.decode("latin-1").partition(":")
                    if key.lower() in ("content-type", "content-length", "cache-control"):
                        self.send_header(key, value.strip())
                self.end_headers()
                while chunk := child.stdout.read1(8192):
                    self.wfile.write(chunk)
                    self.wfile.flush()
            except (BrokenPipeError, ConnectionResetError):
                pass
            finally:
                if child.poll() is None:
                    child.kill()


def save(name, value):
    target = PROFILE / name
    temp = target.with_suffix(f".{os.getpid()}.tmp")
    temp.write_text(json.dumps(value, indent=2), encoding="utf-8")
    temp.replace(target)


def launch(settings, extra):
    # A per-session proxy avoids stale ports when changing inference engines.
    with ThreadingHTTPServer(("127.0.0.1", 0), Bridge) as server:
        server.settings = settings
        base = f"http://127.0.0.1:{server.server_port}/v1"
        threading.Thread(target=server.serve_forever, daemon=True).start()
        context = settings["context"]
        reserve = min(context // 4, 4096)
        model = settings["model"]
        PROFILE.mkdir(parents=True, exist_ok=True)
        profile = PROFILE / "config.json"
        config = json.loads(profile.read_text()) if profile.is_file() else {}
        config.update(provider="openai-chat", model=model, api_base=base,
                      api_key_env="QWEN4_LOCAL_TOKEN", auth="api_key", context_window=context,
                      max_output_tokens=reserve, unbounded_connection_retries=False)
        config.setdefault("compaction", {}).update(
            enabled=True, threshold_tokens=context - reserve,
            reserve_tokens=reserve, keep_recent_tokens=min(context // 3, 8000),
        )
        save("config.json", config)
        names = settings["names"]
        save("models.json", {
            "fetched": time.time(),
            "models": {key: {"display_name": label, "context_window": context,
                             "max_output_tokens": reserve, "visibility": "list",
                             "input_modalities": ["text"], "reasoning": False}
                       for key, label in names.items()},
            "efforts": {"127.0.0.1": {key: "none" for key in names}},
        })
        env = os.environ.copy()
        no_proxy = env.get("NO_PROXY", env.get("no_proxy", "")) + ",localhost,127.0.0.1"
        env.update(FREEHAND_HOME=str(PROFILE), QWEN4_LOCAL_TOKEN="local-only",
                   NO_PROXY=no_proxy, no_proxy=no_proxy)
        cwd = subprocess.check_output(["wslpath", "-u", settings["work_dir"]], text=True).strip()
        return subprocess.call(
            [executable(), "--provider", "openai-chat", "--api-base", base,
             "--api-key-env", "QWEN4_LOCAL_TOKEN", "--model", model, "--effort", "none", *extra],
            cwd=cwd, env=env,
        )


if __name__ == "__main__":
    config = json.loads(Path(sys.argv[2]).read_text(encoding="utf-8"))
    if sys.argv[1] == "prepare":
        install()
        models = json.loads(subprocess.check_output(command(config, "/models") + ["--fail"]))
        if not any(m["id"] == config["model"] for m in models["data"]):
            sys.exit("Model missing in /v1/models")
    elif sys.argv[1] == "start":
        sys.exit(launch(config, sys.argv[3:]))
    else:
        sys.exit("Expected prepare or start")
