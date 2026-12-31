```python
from spikard import ProblemCode


def next_step(code: str) -> str:
    """Say what a client does about the `code` member of a problem document."""
    match code:
        case ProblemCode.VALIDATION_ERROR:
            return "correct the listed fields"
        case ProblemCode.RATE_LIMITED:
            return "wait, then send the request again"
        case _:
            return "report the failure"
```
