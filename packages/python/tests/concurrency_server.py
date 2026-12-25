"""The application that test_concurrency.py starts and sends requests to."""

import asyncio
import os
import sys
import threading
import time
from pathlib import Path
from typing import Any, NoReturn

from spikard import App, ServerConfig

SYNC_WORKERS = 2
THREAD_DIRECTORY = Path("/proc/self/task")

app = App(ServerConfig(port=int(sys.argv[1])), sync_workers=SYNC_WORKERS)

# The jobs of the worker task below. Waiting on it binds the queue to the loop of the startup callback.
jobs: asyncio.Queue[tuple[int, asyncio.Future[int]]] = asyncio.Queue()
background: set[asyncio.Task[None]] = set()
started: list[str] = []
cancelled: list[str] = []
# For each kind of handler, the thread that raised the exception and the one that converted it to text.
exception_threads: dict[str, tuple[int, int]] = {}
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


async def wait_forever(name: str) -> None:
    started.append(name)
    try:
        await asyncio.Event().wait()
    except asyncio.CancelledError:
        cancelled.append(name)
        raise


@app.get("/until-timeout", middleware={"request_timeout": 1})
async def until_timeout() -> None:
    await wait_forever("timeout")


@app.get("/until-disconnect")
async def until_disconnect() -> None:
    await wait_forever("disconnect")


@app.get("/waiting")
async def waiting() -> dict[str, Any]:
    return {"started": started, "cancelled": cancelled}


class ThreadRecordingError(Exception):
    """Records its threads in ``exception_threads``."""

    def __init__(self, kind: str) -> None:
        super().__init__(kind)
        self.kind = kind
        self.raised_on = threading.get_ident()

    def __str__(self) -> str:
        """Record the thread that asks for the text."""
        exception_threads[self.kind] = (self.raised_on, threading.get_ident())
        return self.kind


@app.get("/raise-async")
async def raise_async() -> NoReturn:
    raise ThreadRecordingError("async")


@app.get("/raise-sync")
def raise_sync() -> NoReturn:
    raise ThreadRecordingError("sync")


@app.get("/raised")
async def raised() -> dict[str, Any]:
    return {kind: {"raised_on": first, "converted_on": second} for kind, (first, second) in exception_threads.items()}


@app.get("/exit")
async def leave() -> None:
    sys.exit(3)


async def end_loop() -> None:
    sys.exit(7)


@app.get("/end-loop")
async def start_end_loop() -> None:
    background.add(asyncio.create_task(end_loop()))


if __name__ == "__main__":
    app.run()
