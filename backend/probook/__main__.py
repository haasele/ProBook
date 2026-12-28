"""JSON lines over stdin/stdout. No network port."""
import json
import os
import sys
import threading
from concurrent.futures import ThreadPoolExecutor

from .api import UNLOCKED, App, load_plugins


# Cited in [[Development/Protocol]]
def main():
    out = os.fdopen(os.dup(1), "w", encoding="utf-8", newline="\n")
    os.dup2(2, 1)  # print() in plugins must not disturb the protocol
    sys.stdin.reconfigure(encoding="utf-8")
    lock = threading.Lock()
    app = App()
    load_plugins()

    def handle(request):
        try:
            reply = {"id": request["id"], "result": app.call(request["method"], request.get("params", {}))}
        except Exception as e:
            reply = {"id": request.get("id"), "error": str(e) or type(e).__name__}
        with lock:
            out.write(json.dumps(reply) + "\n")
            out.flush()

    # Commands that write run in the order they arrive (save first, then sync).
    with ThreadPoolExecutor(max_workers=1) as writer, ThreadPoolExecutor(max_workers=4) as readers:
        for line in sys.stdin:
            request = json.loads(line)
            method = request.get("method")
            if method in ("open", "run.reset"):
                handle(request)  # the vault first; stopping must never wait
            else:
                (readers if method in UNLOCKED else writer).submit(handle, request)
        app.runner.reset()


if __name__ == "__main__":
    main()
