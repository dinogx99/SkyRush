"""Replay a skill (`skyrush run --skill NAME`): its steps as a planner's lines.

The steps are written on the 0-1000 grid, so the brain maps them onto the
current frame, then runs them like a model's lines: the same safety gate,
confirmations, dry-run and Esc twice. No model is called. A step where the
user typed a password is never typed: the replay stops before it and says
so. A skill replays as it was shown; when the screen may have changed, run
the request normally instead and the planner uses the skill as a guide.
"""

from __future__ import annotations

from typing import AsyncIterator, Sequence

from ..commands import NORM1000, quote
from ..providers.base import Frame, Message, StreamTiming, ToolSpec
from .steps import SECRET_STEP
from .store import Skill


def replay_lines(skill: Skill) -> tuple[list[str], str]:
    """(lines to run, how it ends): every step up to a secret one."""
    lines: list[str] = []
    for step in skill.steps:
        if step == SECRET_STEP:
            return lines, "stopped before a step where you typed a password: type it yourself, SkyRush never does"
        if step.startswith("#"):
            continue
        lines.append(step)
    return lines, f"replayed skill {skill.name!r}"


class SkillPlanner:
    supports_images = True
    supports_audio_in = False
    coordinate_space = NORM1000

    def __init__(self, skill: Skill):
        self.skill = skill
        self.name = f"skill:{skill.name}"
        self.model = "skill"
        self.sent = False
        self.timing = StreamTiming()

    async def stream(
        self,
        messages: list[Message],
        *,
        images: Sequence[Frame] = (),
        tools: Sequence[ToolSpec] = (),
        max_tokens: int = 800,
    ) -> AsyncIterator[str]:
        self.timing = StreamTiming()
        self.timing.mark_headers()
        lines, summary = replay_lines(self.skill)
        if self.sent:  # a later turn never runs the steps again
            text = f"done {quote(summary)}\n"
        else:
            self.sent = True
            text = "".join(line + "\n" for line in lines) + "wait 300\n" + f"done {quote(summary)}\n"
        self.timing.mark_token()
        yield text
        self.timing.mark_done()
