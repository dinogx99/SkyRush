"""Learning from the user: rules, feedback lessons and taught skills (all on this computer).

store.py    the private learning file and its checks
recall.py   what the planner hears for one request (fenced, untrusted)
steps.py    demonstrations as command lines on the 0-1000 screen grid
replay.py   a skill's steps as a planner's lines, through the safety gate
teach_win.py  recording a demonstration on Windows (listen-only hooks)
"""

from .store import Knowledge, LearnError, Skill

__all__ = ["Knowledge", "LearnError", "Skill"]
