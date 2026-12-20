"""skyrush learn | skills | teach, and what `skyrush run` does with learning.

    skyrush learn                       what SkyRush learned, in short
    skyrush learn rule "TEXT"           add a standing rule ("never close without saving")
    skyrush learn rules                 list them;  skyrush learn forget N  removes rule N
    skyrush learn good ["NOTE"]         the last task was right
    skyrush learn bad "WHAT TO DO"      the last task was wrong, and what to do instead
    skyrush learn lessons               the feedback kept so far
    skyrush learn save-last NAME        keep the last task's steps as a skill
    skyrush learn clear --yes           forget everything learned
    skyrush teach NAME                  show a task once; Esc twice ends it (Windows)
    skyrush skills [show NAME | remove NAME]
    skyrush run --skill NAME            replay a skill (dry-run unless --live)

Everything is stored in the data folder on this computer (learn/store.py).
"""

from __future__ import annotations

import sys

from .config import Config
from .learn import Knowledge, LearnError, Skill
from .learn.steps import SECRET_STEP, describe, to_grid

# Lines that are not steps of the task: talk, bookkeeping, looking.
NOT_STEPS = {"say", "done", "note", "task", "inspect", "point", "answer", "el_answer", "ink"}


def knowledge_for(cfg: Config, args=None) -> Knowledge | None:
    if not cfg.learning or getattr(args, "no_learn", False):
        return None
    return Knowledge.in_data_dir(cfg.data_dir)


def apply_hint(brain, knowledge: Knowledge | None, task: str, out) -> None:
    """Put what was learned for `task` in the planner prompt (never in the run log)."""
    if knowledge is None:
        return
    from .learn import recall

    data = knowledge.load()
    try:
        skills = knowledge.skills()
    except LearnError:
        skills = []
    text = recall.hint(task, data, skills)
    if not text:
        return
    brain.hints.append(text)
    brain.private_hints.append(text)
    lessons = len(recall.relevant_lessons(task, data["lessons"]))
    skill = recall.relevant_skill(task, skills)
    out(
        f"learned: {len(data['rules'])} rule(s), {lessons} related lesson(s)"
        + (f", skill {skill.name!r}" if skill else "")
        + " go to the planner"
    )


def executed_steps(timings, width: int | None, height: int | None) -> list[str]:
    """The run's acting lines on the 0-1000 grid, without refused or failed ones."""
    if not width or not height:
        return []
    steps = []
    for t in timings:
        extra = t.extra or {}
        if extra.get("verdict") == "deny" or extra.get("error"):
            continue
        verb = t.command.split(" ", 1)[0].lower()
        if verb in NOT_STEPS:
            continue
        line = to_grid(t.command, width, height)
        if line:
            steps.append(line)
    return steps


def ask_feedback(knowledge: Knowledge, out) -> None:
    """After a run in a terminal: was it right? The answer becomes a lesson."""
    from .safety.terminal import ask_line

    if sys.stdin is None or not sys.stdin.isatty():
        return
    try:
        answer = ask_line("Was that right? y = yes, n = no, or type what to do differently (Enter skips): ").strip()
    except (EOFError, KeyboardInterrupt, Exception):
        return
    if not answer:
        return
    try:
        if answer.lower() in ("y", "yes", "ok", "good"):
            knowledge.feedback(True)
            out("learned: that was right (skyrush learn save-last NAME keeps it as a skill)")
            return
        fix = ""
        if answer.lower() in ("n", "no", "wrong", "bad"):
            fix = ask_line("What should I do differently next time? (Enter skips): ").strip()
        else:
            fix = answer
        knowledge.feedback(False, fix)
        out("learned: next time, similar tasks get this correction")
    except LearnError as exc:
        out(f"not learned: {exc}")


# --------------------------------------------------------------------- commands
def _store(args) -> Knowledge:
    from .cli import _config_from_args

    return Knowledge.in_data_dir(_config_from_args(args).data_dir)


def cmd_learn(args) -> int:
    k = _store(args)
    action = args.action or "status"
    rest = " ".join(args.text or []).strip()
    try:
        if action == "status":
            data = k.load()
            print(f"Learning file: {k.path}")
            print(f"  rules: {len(data['rules'])}   lessons: {len(data['lessons'])}   skills: {len(data['skills'])}")
            last = data.get("last")
            if last:
                print(f"  last task: {last['task']!r} -> {last['status']} ({len(last['steps'])} steps)")
            print('Teach: skyrush learn rule "..." | skyrush learn good / bad "..." | skyrush teach NAME')
            return 0
        if action == "rule":
            if not rest:
                print('usage: skyrush learn rule "TEXT"', file=sys.stderr)
                return 2
            print(f"rule saved: {k.add_rule(rest)}")
            return 0
        if action == "rules":
            rules = k.rules()
            if not rules:
                print('no rules yet: skyrush learn rule "never close a file without saving"')
            for i, r in enumerate(rules, 1):
                print(f"{i:3}. {r}")
            return 0
        if action == "forget":
            if not rest.isdigit():
                print("usage: skyrush learn forget N   (N from skyrush learn rules)", file=sys.stderr)
                return 2
            print(f"forgot: {k.remove_rule(int(rest))}")
            return 0
        if action in ("good", "bad"):
            if action == "bad" and not rest:
                print('say what to do instead: skyrush learn bad "use the Save button, not Ctrl+S"', file=sys.stderr)
                return 2
            lesson = k.feedback(action == "good", rest)
            print(f"learned from {lesson['task']!r}: {'right' if lesson['good'] else 'wrong'}")
            return 0
        if action == "lessons":
            lessons = k.lessons()
            if not lessons:
                print("no feedback yet: after a run, answer the question, or use skyrush learn good / bad")
            for lesson in lessons[-30:]:
                mark = "right" if lesson["good"] else "WRONG"
                fix = f" -> {lesson['correction']}" if lesson["correction"] else ""
                print(f"- [{mark}] {lesson['task']}{fix}")
            return 0
        if action == "save-last":
            if not rest:
                print("usage: skyrush learn save-last NAME", file=sys.stderr)
                return 2
            last = k.last()
            if not last or not last["steps"]:
                print("no finished task with steps to save yet", file=sys.stderr)
                return 1
            skill = k.add_skill(
                Skill(name=rest, request=args.request or last["task"], steps=last["steps"], source="saved"),
                replace=args.replace,
            )
            print(f'skill saved: {skill.name} ({len(skill.steps)} steps). Replay: skyrush run --skill "{skill.name}"')
            return 0
        if action == "clear":
            if not args.yes:
                print("this forgets every rule, lesson and skill; add --yes to confirm", file=sys.stderr)
                return 2
            k.clear()
            print("forgot everything learned")
            return 0
    except LearnError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 1
    print(f"unknown action {action!r}", file=sys.stderr)
    return 2


def print_skill(skill: Skill) -> None:
    apps = f" (in {', '.join(skill.apps)})" if skill.apps else ""
    print(f"{skill.name}: {skill.request}{apps} [{skill.source}]")
    for i, step in enumerate(skill.steps, 1):
        print(f"  {i:2}. {describe(step):55}  {'' if step.startswith('#') else step}")


def cmd_skills(args) -> int:
    k = _store(args)
    action = args.action or "list"
    name = " ".join(args.name or []).strip()
    try:
        if action == "list":
            skills = k.skills()
            if not skills:
                print('no skills yet: skyrush teach "NAME" (show it once), or skyrush learn save-last NAME')
            for s in skills:
                print(f"- {s.name}: {s.request} ({len(s.steps)} steps, {s.source})")
            return 0
        skill = k.skill(name) if name else None
        if skill is None:
            print(f"no skill named {name!r}; list them with: skyrush skills", file=sys.stderr)
            return 1
        if action == "show":
            print_skill(skill)
            return 0
        if action == "remove":
            k.remove_skill(skill.name)
            print(f"removed skill {skill.name}")
            return 0
    except LearnError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 1
    print(f"unknown action {action!r}", file=sys.stderr)
    return 2


def cmd_teach(args) -> int:
    """Record a demonstration (Windows), show it, and save it as a skill."""
    if sys.platform != "win32":
        print(
            "teach mode records with Windows input hooks; on this system use skyrush learn save-last", file=sys.stderr
        )
        return 2
    from .capture.displays import pick_display
    from .cli import _config_from_args
    from .learn.steps import Screen, StepBuilder
    from .learn.teach_win import Recorder

    cfg = _config_from_args(args)
    k = Knowledge.in_data_dir(cfg.data_dir)
    try:
        from .learn.store import clean_name

        name = clean_name(" ".join(args.name))
        if k.skill(name) and not args.replace:
            print(f"a skill named {name!r} exists; pick another name or add --replace", file=sys.stderr)
            return 2
    except LearnError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 2
    display = pick_display(cfg.display)
    builder = StepBuilder(Screen(display.x, display.y, display.width_pt, display.height_pt))
    print(f"Teaching {name!r} on display {display.display_id}. Do the task now, the way you want it done.")
    print("Recorded: clicks, drags, scrolls, typed text and shortcuts. Not recorded: window titles, and")
    print("text typed into password boxes or that looks like a secret. Press Esc twice when you are done.")

    def show(step: str) -> None:
        if step != "press escape":
            print(f"  + {describe(step)}")

    try:
        steps, why = Recorder(builder, on_step=show).run(seconds=args.seconds)
    except RuntimeError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 1
    print(f"stopped: {why}")
    if not [s for s in steps if s != SECRET_STEP]:
        print("nothing was recorded; nothing saved")
        return 1
    skill = Skill(name=name, request=args.request or name, steps=steps, apps=builder.apps, source="taught")
    print_skill(skill)
    if builder.skipped:
        print(f"({builder.skipped} action(s) on another display were left out)")
    if args.json:
        # For a program that shows the steps and saves what the user keeps.
        import json

        print("SKYRUSH_SKILL " + json.dumps(skill.to_json(), ensure_ascii=False), flush=True)
        return 0
    if not args.yes:
        from .safety.terminal import ask_line

        try:
            if ask_line("Save this skill? [Y/n] ").strip().lower() in ("n", "no"):
                print("not saved")
                return 1
            if not args.request:
                said = ask_line(f"How would you ask for it? (Enter keeps {name!r}): ").strip()
                if said:
                    skill.request = said
        except EOFError:
            print("no terminal to confirm in; add --yes to save without asking", file=sys.stderr)
            return 2
    try:
        saved = k.add_skill(skill, replace=args.replace)
    except LearnError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 1
    print(f"skill saved: {saved.name}. SkyRush now uses it as a guide for similar requests;")
    print(f'replay it exactly with: skyrush run --skill "{saved.name}" (dry-run first, then --live)')
    return 0


def register(sub, common) -> None:
    lp = sub.add_parser("learn", help="what SkyRush learned from you: rules, feedback, saved tasks")
    common(lp)
    lp.add_argument(
        "action",
        nargs="?",
        choices=["status", "rule", "rules", "forget", "good", "bad", "lessons", "save-last", "clear"],
    )
    lp.add_argument("text", nargs="*", help="the rule, correction, rule number or skill name")
    lp.add_argument("--request", help="save-last: how you would ask for this skill")
    lp.add_argument("--replace", action="store_true", help="save-last: replace a skill with the same name")
    lp.add_argument("--yes", action="store_true", help="clear: confirm")
    lp.set_defaults(func=cmd_learn)

    sp = sub.add_parser("skills", help="list, show or remove taught skills")
    common(sp)
    sp.add_argument("action", nargs="?", choices=["list", "show", "remove"])
    sp.add_argument("name", nargs="*")
    sp.set_defaults(func=cmd_skills)

    tp = sub.add_parser("teach", help="show SkyRush a task once and keep it as a skill (Windows)")
    common(tp)
    tp.add_argument("name", nargs="+", help="a short name for the skill")
    tp.add_argument("--request", help="how you would ask for it (default: the name)")
    tp.add_argument("--seconds", type=float, default=300.0, help="stop recording after this long (default 300)")
    tp.add_argument("--replace", action="store_true", help="replace a skill with the same name")
    tp.add_argument("--yes", action="store_true", help="save without asking")
    tp.add_argument("--json", action="store_true", help="print the recording as JSON instead of saving it")
    tp.set_defaults(func=cmd_teach)
