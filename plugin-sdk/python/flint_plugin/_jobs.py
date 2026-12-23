"""Work on other cores. A job runs in a fresh copy of the plugin, which is told and tells nothing
but bytes: here those are Python's own pickles."""

import functools
import pickle
from collections.abc import Callable, Generator
from typing import Any, Generic, ParamSpec, TypeVar

from . import server
from ._loop import arrived, call, loop, wait_for
from .types import Err

Given = ParamSpec("Given")
Found = TypeVar("Found")

jobs: dict[str, "Job"] = {}
_running = {}


class Work(Generic[Found]):
    """A job that is being done: `await` it for what comes out of it. A `JobError` if it fails."""

    def __init__(self, name: str, given):
        self._number = server.start_job(name, pickle.dumps(given))
        self._name = name
        self._future = wait_for("job", self._number)
        self._heard = None
        _running[self._number] = self

    def __await__(self) -> Generator[Any, None, Found]:
        return self._future.__await__()

    def heard(self, run):
        """Has `run` called with whatever the job tells on the way (`progress`)."""
        self._heard = run
        return self

    def stop(self) -> None:
        """Ends it. Whoever waits for it gets None."""
        if _running.pop(self._number, None):
            server.cancel_job(self._number)
            if not self._future.done():
                self._future.set_result(None)


class JobError(Exception):
    """A job did not come to an end; the text says why."""


class Job(Generic[Given, Found]):
    """A function that is done on another core. `run` is the function itself: it does the work here and now."""

    def __init__(self, run: Callable[Given, Found]):
        functools.update_wrapper(self, run)
        self.run = run
        self.name = run.__name__
        if self.name in jobs:
            raise ValueError(f"there are two jobs `{self.name}`")
        jobs[self.name] = self

    def __call__(self, *args: Given.args, **named: Given.kwargs) -> Work[Found]:
        return Work(self.name, (args, named))


def job(run: Callable[Given, Found]) -> Job[Given, Found]:
    """Makes a function that is done on another core while the game goes on: `found = await count(x, z)`.

    It runs in a fresh copy of the plugin, which knows nothing of what this one keeps in its variables,
    and nothing comes later there: no ticks, forms or web requests. `count.run(x, z)` does it here and now.
    """
    return Job(run)


def progress(part) -> None:
    """In a job: tells whoever started it how far it is, or a part of what it found."""
    server.job_progress(pickle.dumps(part))


def do(name: str, given: bytes) -> bytes:
    """Does a job, in the copy of the plugin that is there for it."""
    args, named = pickle.loads(given)
    result = jobs[name].run(*args, **named)
    if hasattr(result, "__await__"):
        task = loop.create_task(result)
        loop.run_ready()
        if not task.done():
            raise RuntimeError("it waits for something that does not come in a job: no ticks pass there, and nobody answers")
        result = task.result()
    return pickle.dumps(result)


def job_told(number: int, part: bytes) -> bool:
    work = _running.get(number)
    if work and work._heard:
        call(f"what hears of the job {work._name}", work._heard, pickle.loads(part))
    return work is not None


def job_over(number: int, end) -> bool:
    work = _running.pop(number, None)
    if work is None:
        return False
    if isinstance(end, Err):
        return arrived("job", number, error=JobError(f"{work._name}: {end.value}"))
    return arrived("job", number, pickle.loads(end.value))
