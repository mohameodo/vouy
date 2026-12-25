from dataclasses import dataclass
from typing import Callable

SCENARIOS = []


class Skip(Exception):
    pass


@dataclass
class Scenario:
    group: str
    name: str
    run: Callable
    timeout: float
    interop: bool

    @property
    def full_name(self):
        return f"{self.group}.{self.name}"


def scenario(group, timeout=20, interop=False):
    def register(function):
        SCENARIOS.append(Scenario(group, function.__name__, function, timeout, interop))
        return function

    return register
