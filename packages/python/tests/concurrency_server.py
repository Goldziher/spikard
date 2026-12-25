"""The application that test_concurrency.py starts and sends requests to."""

import asyncio
import os
import sys
import threading
import time
from pathlib import Path
from typing import Any

from spikard import App, ServerConfig

SYNC_WORKERS = 2
THREAD_DIRECTORY = Path("/proc/self/task")

app = App(ServerConfig(port=int(sys.argv[1])), sync_workers=SYNC_WORKERS)

# The jobs of the worker task below. Waiting on it binds the queue to the loop of the startup callback.
jobs: asyncio.Queue[tuple[int, asyncio.Future[int]]] = asyncio.Queue()
background: set[asyncio.Task[None]] = set()
cancelled: list[str] = []
sync_lock = threading.Lock()
sync_state = {"running": 0, "peak": 0}


def count_threads() -> int | None:
    """Every thread of the process, also those Python does not know. Only Linux has the directory."""
    return len(list(THREAD_DIRECTORY.iterdir())) if THREAD_DIRECTORY.is_dir() else None


async def double_jobs() -> None:
    while True:
        number, result = await jobs.get()
        result.set_result(number * 2)


@app.on_startup
async def start_worker() -> None:
    background.add(asyncio.create_task(double_jobs()))
    await asyncio.sleep(0)


@app.get("/double/{number:int}")
async def double(number: int) -> dict[str, Any]:
    result: asyncio.Future[int] = asyncio.get_running_loop().create_future()
    await jobs.put((number, result))
    return {"result": await result}


@app.get("/where")
async def where() -> dict[str, Any]:
    return {"thread": threading.current_thread().name, "on_app_loop": asyncio.get_running_loop() is app.loop}


@app.get("/wait")
async def wait() -> dict[str, Any]:
    await asyncio.sleep(0.1)
    return {"threads": count_threads()}


@app.get("/cpus")
def cpus() -> dict[str, Any]:
    return {"cpus": os.cpu_count() or 1}


@app.get("/block")
def block() -> dict[str, Any]:
    with sync_lock:
        sync_state["running"] += 1
        sync_state["peak"] = max(sync_state["peak"], sync_state["running"])
    time.sleep(0.5)
    with sync_lock:
        sync_state["running"] -= 1
        return {"peak": sync_state["peak"]}


@app.get("/forever", middleware={"request_timeout": 1})
async def forever() -> None:
    try:
        await asyncio.Event().wait()
    except asyncio.CancelledError:
        cancelled.append("forever")
        raise


@app.get("/cancelled")
async def list_cancelled() -> dict[str, Any]:
    return {"cancelled": cancelled}


@app.get("/exit")
async def leave() -> None:
    sys.exit(3)


if __name__ == "__main__":
    app.run()
