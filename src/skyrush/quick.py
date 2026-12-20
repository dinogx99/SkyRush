"""Spoken requests that need no model: what the Windows overlay runs at once.

`instant.py` is the small grammar every client shares, matched by exact
phrasing. This one is for a user who talks to the agent all the time
(capability `voice.always` or `converse`): it reads speech the way people say
it ("okay, can you open YouTube for me please"), knows web sites, searches,
window and editing commands, and cuts a sentence with several requests into
its parts, so the first one runs while the model only plans what is left.

    plan("open notepad and type hello")   -> [open "notepad"], [type "hello"]
    plan("search for cats on youtube")    -> [open "https://www.youtube.com/results?search_query=cats"]
    plan("open chrome and book a flight") -> [open "chrome"], then the model for "book a flight"

Everything here becomes ordinary command lines and goes through the safety
gate, the mode and the client like a line the model wrote. What it does not
know returns no steps and goes to the model.

`is_request` answers the other question an open microphone brings: was that
said to the agent at all? Talk in the room, a meeting or a video is not a
request, so nothing is done for it.
"""

from __future__ import annotations

import re
from dataclasses import dataclass, field
from datetime import datetime
from urllib.parse import quote_plus

from . import figures, health, instant
from .commands import quote

# ------------------------------------------------------------------ cleaning

_LEAD = re.compile(
    r"^(?:(?:um+|uh+|er+|ah+|oh|well|so|now|then|okay|ok|alright|right|hey|hi|hello|yes|yeah|please|just|also|and|"
    r"sky[\s-]*(?:rush|rash|brush)|skyrush|free\s+fall|can\s+you|could\s+you|would\s+you|will\s+you|can\s+we|let'?s|let\s+us|go\s+ahead\s+and|"
    r"i\s+want\s+you\s+to|i\s+need\s+you\s+to|i'?d\s+like\s+you\s+to|i\s+would\s+like\s+you\s+to|i\s+want\s+to|"
    r"i\s+need\s+to|i'?d\s+like\s+to|i\s+would\s+like\s+to|try\s+to|help\s+me(?:\s+to)?|you\s+can|you\s+should)"
    r"(?:[\s,.!]+|$))+",
    re.I,
)
_TRAIL = re.compile(
    r"(?:[\s,]+(?:please|for\s+me|now|right\s+now|okay|ok|thanks|thank\s+you|real\s+quick|quickly|immediately))+$",
    re.I,
)


def clean(text: str) -> str:
    """The request without what people say around it."""
    s = " ".join((text or "").replace("’", "'").split()).strip()
    s = s.rstrip(" .!?,;")
    s = _LEAD.sub("", s).strip()
    s = _TRAIL.sub("", s).rstrip(" .!?,;")
    return s


# ---------------------------------------------------------------- what it knows

# Sites people name without an address. Apps with the same name win where the
# client has them (APP_FIRST): the site opens when the app is not installed.
SITES = {
    "youtube": "https://www.youtube.com",
    "google": "https://www.google.com",
    "gmail": "https://mail.google.com",
    "google mail": "https://mail.google.com",
    "my email": "https://mail.google.com",
    "google maps": "https://www.google.com/maps",
    "maps": "https://www.google.com/maps",
    "google drive": "https://drive.google.com",
    "google docs": "https://docs.google.com",
    "google sheets": "https://sheets.google.com",
    "google calendar": "https://calendar.google.com",
    "google translate": "https://translate.google.com",
    "google meet": "https://meet.google.com",
    "facebook": "https://www.facebook.com",
    "messenger": "https://www.messenger.com",
    "instagram": "https://www.instagram.com",
    "tiktok": "https://www.tiktok.com",
    "twitter": "https://x.com",
    "x": "https://x.com",
    "linkedin": "https://www.linkedin.com",
    "reddit": "https://www.reddit.com",
    "github": "https://github.com",
    "wikipedia": "https://www.wikipedia.org",
    "amazon": "https://www.amazon.com",
    "ebay": "https://www.ebay.com",
    "netflix": "https://www.netflix.com",
    "airtable": "https://airtable.com",
    "notion": "https://www.notion.so",
    "canva": "https://www.canva.com",
    "figma": "https://www.figma.com",
    "trello": "https://trello.com",
    "pinterest": "https://www.pinterest.com",
    "twitch": "https://www.twitch.tv",
    "stack overflow": "https://stackoverflow.com",
    "hugging face": "https://huggingface.co",
    "gemini": "https://gemini.google.com",
    "chatgpt": "https://chatgpt.com",
    "chat gpt": "https://chatgpt.com",
    "claude": "https://claude.ai",
    "whatsapp": "https://web.whatsapp.com",
    "telegram": "https://web.telegram.org",
    "discord": "https://discord.com/app",
    "slack": "https://app.slack.com",
    "spotify": "https://open.spotify.com",
}
APP_FIRST = frozenset(
    {"chatgpt", "chat gpt", "claude", "whatsapp", "telegram", "discord", "slack", "spotify", "netflix", "notion"}
    | {"figma", "messenger", "google drive"}
)

_SEARCH = {
    "google": "https://www.google.com/search?q={}",
    "the web": "https://www.google.com/search?q={}",
    "the internet": "https://www.google.com/search?q={}",
    "internet": "https://www.google.com/search?q={}",
    "chrome": "https://www.google.com/search?q={}",
    "the browser": "https://www.google.com/search?q={}",
    "youtube": "https://www.youtube.com/results?search_query={}",
    "google maps": "https://www.google.com/maps/search/{}",
    "maps": "https://www.google.com/maps/search/{}",
    "wikipedia": "https://en.wikipedia.org/w/index.php?search={}",
    "amazon": "https://www.amazon.com/s?k={}",
    "github": "https://github.com/search?q={}",
    "reddit": "https://www.reddit.com/search/?q={}",
    "images": "https://www.google.com/search?tbm=isch&q={}",
    "google images": "https://www.google.com/search?tbm=isch&q={}",
}
# "search for a job": what to look for depends on the person, so the model
# talks about it first instead of sending "a job" to a search engine.
_PERSONAL = re.compile(
    r"^(?:an?|some|the\s+best|the\s+right|any|good|new|my)\b|"
    r"\b(?:jobs?|work|career|position|internship|flights?|tickets?|trip|travel|holiday|vacation|hotels?|apartments?|flats?|"
    r"house|rooms?|car|laptop|computer|phone|gifts?|presents?|doctor|dentist|lawyer|course|school|university|compan(?:y|ies)|"
    r"clients?|customers?|suppliers?|investors?|someone|somebody|something|anything)\b",
    re.I,
)
# Named closely enough to be looked up at once.
_SPECIFIC = re.compile(r"\b(?:flights?|tickets?|trains?|hotels?)\s+(?:\w+\s+)?(?:to|in|from|for)\s+\w", re.I)
_PLACES = "|".join(sorted(map(re.escape, _SEARCH), key=len, reverse=True))
_SEARCHES = (
    # "search youtube for cats"
    re.compile(rf"^(?:search|look\s+on|look\s+in)\s+(?:on\s+)?(?P<place>{_PLACES})\s+for\s+(?P<what>.+)$", re.I),
    # "search for cats on youtube", "look up cats", "google cats"
    re.compile(
        rf"^(?:search(?:\s+for)?|look\s+up|google|find\s+me)\s+(?P<what>.+?)"
        rf"(?:\s+(?:on|in|from|with|using)\s+(?P<place>{_PLACES}))?$",
        re.I,
    ),
)
# "search it", "search the page": what is on the screen decides.
_NOT_A_SEARCH = re.compile(
    r"^(?:it|this|that|them|the\s+page|this\s+page|here|in\b.*|on\b.*|for|box|bar|the\s+(?:box|bar|field))$", re.I
)

_OPEN = re.compile(r"^(?:open(?:\s+up)?|launch|start|run|go\s+to|visit|show\s+me|bring\s+up|switch\s+to)\s+(.+)$", re.I)
_OPEN_TRIM = re.compile(
    r"^(?:the|my|a|an)\s+|\s+(?:app|application|program|website|site|web\s*site|page|homepage)$", re.I
)
# "the browser Google Chrome", "the app called Spotify": the name is the rest.
_OPEN_KIND = re.compile(
    r"^(?:(?:the|my)\s+)?(?:web\s+)?(?:browser|app|application|program|website|site)\s+(?:called\s+|named\s+)?(?=\w)",
    re.I,
)
_DOT_COM = re.compile(r"\s+dot\s+(com|org|net|io|ai|co|dev|app)\b", re.I)

_WINDOW = re.compile(
    r"^(close|quit|exit|kill|minimi[sz]e|maximi[sz]e|restore|hide)"
    r"(?:\s+(?:down\s+)?(.+))?$",
    re.I,
)
_WINDOW_VERB = {"quit": "close", "exit": "close", "kill": "close", "minimise": "minimize", "maximise": "maximize"}
_WINDOW_VERB["hide"] = "minimize"
_THIS_WINDOW = re.compile(
    r"^(?:it|this|that|(?:the|this|that|current)\s+(?:window|app|application|program)|window)$", re.I
)
# "make Chrome bigger", "put it on full screen", "make the window small"
_SIZE = re.compile(
    r"^(?:make|put|turn|set|get|change|resize)\s+(?P<what>.+?)\s+(?:(?:in|on|to|at|into)\s+)?(?:a\s+|the\s+)?(?:(?:more|much|very|really)\s+)?"
    r"(?P<size>full\s*-?\s*screen|bigger|big|larger|large|maxim\w+|full\s+size|huge|smaller|small|normal|tiny)"
    r"(?:\s+(?:size|mode|window))?(?:\s+(?:again|please))?$",
    re.I,
)
_BIG = re.compile(r"^(?:full|big|larg|max|huge)", re.I)
_NOT_A_WINDOW = re.compile(
    r"\b(?:text|font|letters?|words?|picture|image|photo|video|title|page|icons?|cursor|mouse|table|column|row|chart|zoom)\b",
    re.I,
)
# "set the volume to ten percent"
_NUMBERS = {w: i for i, w in enumerate("zero one two three four five six seven eight nine ten".split())}
_NUMBERS |= {
    "fifteen": 15,
    "twenty": 20,
    "twenty five": 25,
    "thirty": 30,
    "forty": 40,
    "fifty": 50,
    "half": 50,
    "sixty": 60,
}
_NUMBERS |= {
    "seventy": 70,
    "seventy five": 75,
    "eighty": 80,
    "ninety": 90,
    "a hundred": 100,
    "one hundred": 100,
    "hundred": 100,
}
_NUMBERS |= {"maximum": 100, "max": 100, "full": 100, "minimum": 5}
_VOLUME = re.compile(
    r"^(?:(?:set|put|turn|make|change|bring|lower|raise|increase|decrease|reduce)\s+)?(?:the\s+|my\s+)?(?:sound|volume|audio)(?:\s+(?:up|down|level))?\s+"
    r"(?:to\s+|at\s+|on\s+)?(?:the\s+)?(?P<n>\d{1,3}|[a-z]+(?:[\s-](?!per)[a-z]+)?)\s*(?:%|percent|per\s+cent)?$",
    re.I,
)
_THIS_TAB = re.compile(r"^(?:(?:the|this|that|current)\s+)?tab$", re.I)

# Whole phrases for one shortcut. Keys in this package's names (delete is
# Backspace, forwarddelete is Delete).
_KEYS = {
    ("control", "a"): r"select\s+(?:all|everything)(?:\s+of\s+it)?",
    ("control", "c"): r"copy(?:\s+(?:it|this|that|the\s+text|all))?",
    ("control", "x"): r"cut(?:\s+(?:it|this|that))?",
    ("control", "v"): r"paste(?:\s+(?:it|this|that|here))?",
    ("control", "s"): r"save(?:\s+(?:it|this|that|the\s+(?:file|document|page)))?",
    ("control", "z"): r"undo(?:\s+(?:it|this|that))?|scratch\s+that|take\s+that\s+back",
    ("control", "y"): r"redo(?:\s+(?:it|this|that))?",
    ("control", "p"): r"print(?:\s+(?:it|this|that|the\s+(?:page|document)))?",
    ("control", "w"): r"close\s+(?:(?:the|this|that|current)\s+)?tab",
    ("control", "shift", "t"): r"(?:reopen|restore)\s+(?:the\s+)?(?:last\s+|closed\s+)*tab",
    ("control", "t"): r"(?:open\s+)?(?:a\s+)?new\s+tab",
    ("control", "n"): r"(?:open\s+)?(?:a\s+)?new\s+window",
    ("control", "tab"): r"next\s+tab",
    ("control", "shift", "tab"): r"(?:previous|last)\s+tab",
    ("return",): r"(?:press|hit|click)\s+enter|enter|new\s+line|next\s+line|submit(?:\s+it)?",
    ("escape",): r"(?:press|hit)\s+escape|escape",
    ("delete",): r"backspace|(?:press|hit)\s+backspace",
    ("forwarddelete",): r"delete(?:\s+(?:it|this|that|the\s+selection|selected))?|(?:press|hit)\s+delete",
    ("cmd", "d"): r"(?:show|go\s+to)\s+(?:the\s+|my\s+)?desktop|minimi[sz]e\s+(?:everything|all(?:\s+windows)?)",
    ("cmd",): r"(?:open|show)\s+(?:the\s+)?start\s+menu|start\s+menu",
    ("cmd", "shift", "s"): r"(?:take|make|grab)\s+(?:a\s+)?screen\s*shot|screen\s*shot",
    ("option", "tab"): r"switch\s+(?:the\s+)?(?:window|app)s?|(?:previous|last)\s+window",
    (
        "volumeup",
    ): r"(?:turn\s+(?:the\s+|it\s+)?(?:volume\s+)?up(?:\s+the\s+volume)?|volume\s+up|louder|increase\s+(?:the\s+)?volume)",
    (
        "volumedown",
    ): r"(?:turn\s+(?:the\s+|it\s+)?(?:volume\s+)?down(?:\s+the\s+volume)?|volume\s+down|quieter|(?:decrease|lower)\s+(?:the\s+)?volume)",
    (
        "mute",
    ): r"mute(?:\s+(?:the\s+)?(?:sound|volume|computer|audio))?|unmute(?:\s+(?:the\s+)?(?:sound|volume|computer|audio))?",
    ("control", "delete"): r"(?:delete|remove|erase)\s+(?:the\s+)?last\s+word",
    ("control", "b"): r"bold|make\s+(?:it|this|that)\s+bold",
    ("control", "i"): r"italics?|make\s+(?:it|this|that)\s+italic",
    ("control", "f"): r"find\s+(?:on|in)\s+(?:the\s+|this\s+)?(?:page|document|file)",
    ("f5",): r"(?:refresh|reload)(?:\s+(?:it|this|that|(?:the\s+|this\s+)?(?:page|tab|site|website)))?",
    ("option", "left"): r"go\s+back(?:\s+(?:a|one)\s+page)?|(?:previous|last)\s+page",
    ("option", "right"): r"go\s+forward(?:\s+(?:a|one)\s+page)?",
    ("f11",): r"full\s*screen|(?:enter|exit|leave)\s+full\s*screen",
    ("space",): r"(?:pause|resume|play)(?:\s+(?:it|this|that|the\s+(?:video|music|song)))?",
}
_KEYS_RX = [(keys, re.compile(rf"^(?:{rx})$", re.I)) for keys, rx in _KEYS.items()]
_CLEAR = re.compile(
    r"^(?:clear|delete|erase|remove)\s+(?:everything|all(?:\s+of\s+it)?|all\s+the\s+text|the\s+text)$", re.I
)

_CLICK = re.compile(
    r"^(?:(double|right)[\s-]+)?(?:click|tap|press|hit|select|choose|push)\s+(?:on\s+)?(?:the\s+|a\s+)?(.+?)"
    r"(?:\s+(?:button|link|tab|icon|option|menu|checkbox|field|box))?$",
    re.I,
)
_PLAY = re.compile(r"^(?:play|watch|put\s+on)\s+(?P<what>.+?)\s+on\s+youtube$", re.I)
_INSTALL = re.compile(r"^(?:install|download\s+and\s+install)\s+(?:the\s+)?(?P<what>[\w .+-]{2,40}?)(?:\s+app)?$", re.I)
_STOP = re.compile(
    r"^(?:(?:no|wait|please)[\s,]+)*(?:stop|cancel|abort|halt|quit)"
    r"(?:[\s,]+(?:it|that|this|everything|all|now|stop|cancel|working|doing\s+(?:it|that|this)|"
    r"(?:the\s+|this\s+|that\s+|all\s+)?(?:tasks?|work|action)))*$",
    re.I,
)
_MUTE = re.compile(
    r"^(?:stop\s+listening(?:\s+to\s+me)?|don'?t\s+listen|mute\s+(?:yourself|the\s+mic(?:rophone)?|my\s+mic(?:rophone)?)|"
    r"turn\s+off\s+(?:the\s+|your\s+|my\s+)?mic(?:rophone)?)$",
    re.I,
)
# The start of a change to what is being done now, not of another task.
_REDIRECT = re.compile(
    r"^(?:no\b|not\s+(?:that|this|there)|wait\b|actually\b|instead\b|i\s+mean(?:t)?\b|rather\b|sorry\b)|\binstead$",
    re.I,
)
_SEND = re.compile(r"^send(?:\s+(?:it|this|that|the\s+(?:message|email|mail)|message|now))?$", re.I)
_TYPE = re.compile(
    r"^(?:type|write|enter|dictate)\s+(?:down\s+|in\s+|the\s+text\s+|the\s+words?\s+)?(.+)$", re.I | re.S
)
# "write an email to Sara", "type a reply": a text the model must make up.
_COMPOSE = re.compile(
    r"^(?:an?|the|my|some|me|this|that|him|her|them|to|about)\b|\b(?:email|e-mail|message|reply|letter|essay|poem|story|"
    r"article|post|comment|summary|list|code|script|function|program|paragraph|report)\b",
    re.I,
)
# "say I will be late" types it, word for word, where the cursor is.
_SAY = re.compile(
    r"^say\s*[:,]?\s+(?!(?:something|anything|nothing|it|that|this|(?:what|when|how|who|why)(?!\s+\S+\s+\S)|no\s+more|again|cheese|to\s+\w+|"
    r"(?:hi|hello|goodbye|bye|thanks?)\s+to)\b)(?P<words>.+)$",
    re.I | re.S,
)
_LITERAL = re.compile(
    r"^(?:type|write|enter|dictate)\s*:?\s+(?:down\s+|in\s+|the\s+text\s+|the\s+words?\s+)?(.+)$", re.I | re.S
)
# What may follow the words themselves: "say hello and send it".
_THEN = re.compile(
    r"[\s,.]+(?:and\s+then|and|then)\s+(?P<then>send(?:\s+(?:it|this|that|the\s+message))?|submit(?:\s+it)?|"
    r"(?:press|hit)\s+(?:enter|send)|save(?:\s+(?:it|this))?)$",
    re.I,
)
_INTO = re.compile(r"\s+(?:in|into|on|to)\s+(?:the\s+|a\s+|my\s+)?[\w .'-]{2,40}$", re.I)


@dataclass
class Step:
    """One request, ready to run. `lines`: command lines. `name`: an element
    to find on the screen and click (count, button), and what to do when
    nothing has that name (`lines`, else the model). `rest`: for the model."""

    title: str
    lines: list[str] = field(default_factory=list)
    intent: instant.Intent | None = None
    name: str = ""
    button: str = "left"
    count: int = 1
    fallback_url: str = ""
    rest: bool = False
    health: str = ""  # the language to tell the computer's condition in


def _spoken(text: str) -> str:
    """The request from its verb on, with the words after it left alone. The
    full stop speech recognition ends a short phrase with is not the user's."""
    s = _LEAD.sub("", " ".join((text or "").replace("’", "'").split())).strip()
    return s[:-1] if s.endswith(".") and not s.endswith("..") and s.count(".") == 1 else s


def _say(text: str) -> list[Step]:
    s = _spoken(text)
    then = None
    if (m := _THEN.search(s)) is not None:
        s, then = s[: m.start()], m["then"]
    if (m := _SAY.match(s)) is None:
        return []
    words = m["words"].strip()
    steps = [Step(text, [f"type {quote(instant._quoted(words) or words)}"])]
    if then and (step := one(then)) is not None:
        steps.append(step)
    return steps


_OPS = {"plus": "+", "minus": "-", "times": "*", "multiplied by": "*", "x": "*", "divided by": "/", "over": "/"}
_OPS |= {"+": "+", "-": "-", "*": "*", "/": "/", "×": "*", "÷": "/"}
_SUM = re.compile(
    r"^(?:what(?:'s|\s+is)|how\s+much\s+is|calculate|compute)\s+(?P<a>\d[\d,]*(?:\.\d+)?)\s*"
    r"(?P<op>plus|minus|times|multiplied\s+by|x|divided\s+by|over|percent\s+of|%\s+of|[-+*/×÷])\s*(?P<b>\d[\d,]*(?:\.\d+)?)$",
    re.I,
)
_CLOCK = re.compile(r"^(?:what\s+time\s+is\s+it|what(?:'s|\s+is)\s+the\s+time|tell\s+me\s+the\s+time)$", re.I)
_DATE = re.compile(
    r"^(?:what(?:'s|\s+is)\s+(?:the\s+|today'?s\s+)date(?:\s+today)?|what\s+day\s+is\s+(?:it|today)(?:\s+today)?)$",
    re.I,
)


def answer(text: str) -> str | None:
    """A question this computer answers by itself: the time, the date, a sum."""
    s = clean(text)
    if _CLOCK.match(s):
        return f"It is {datetime.now().strftime('%I:%M %p').lstrip('0')}."
    if _DATE.match(s):
        now = datetime.now()
        return f"Today is {now.strftime('%A, %B')} {now.day}, {now.year}."
    if (m := _SUM.match(s)) is None:
        return None
    a, b = (float(m[k].replace(",", "")) for k in "ab")
    op = " ".join(m["op"].lower().split())
    if op.endswith("of"):
        value = a * b / 100
    elif _OPS[op] == "/":
        if b == 0:
            return "Nothing can be divided by zero."
        value = a / b
    else:
        value = {"+": a + b, "-": a - b, "*": a * b}[_OPS[op]]
    return f"{m['a']} {op} {m['b']} is {round(value, 6):,.10g}."


def _press(keys: tuple[str, ...]) -> str:
    return "press " + "+".join(keys)


def _site(name: str) -> str | None:
    return SITES.get(re.sub(r"\s+", " ", name.lower()).strip())


def _open(rest: str, title: str, windows: bool) -> Step | None:
    name = _DOT_COM.sub(lambda m: "." + m[1].lower(), rest).strip()
    name = _OPEN_KIND.sub("", name) or name
    while (shorter := _OPEN_TRIM.sub("", name).strip()) != name and shorter:
        name = shorter
    url = _site(name)
    if url and name.lower() not in APP_FIRST:
        return Step(title, [f"open {quote(url)}"])
    if re.fullmatch(r"[\w-]+(?:\.[\w-]+)+(?:/\S*)?", name):
        name = name if re.search(r"\.exe$", name, re.I) else f"https://{name}"
        return Step(title, [f"open {quote(name)}"])
    intent = instant.match(f"open {name}")
    if intent is None or intent.kind != "open":
        return None
    return Step(title, [f"open {quote(intent.text)}"], fallback_url=url or "")


def _search(s: str, title: str) -> Step | None:
    for rx in _SEARCHES:
        if (m := rx.match(s)) is None:
            continue
        what = m["what"].strip().strip("\"'“”")
        if not what or _NOT_A_SEARCH.match(what):
            return None
        vague = _PERSONAL.search(what) and not _SPECIFIC.search(what)
        if not m["place"] and (vague or re.match(r"find\s+me\b|search\s+(?!for\b)", s, re.I)):
            return None
        place = " ".join((m["place"] or "google").lower().split())
        url = _SEARCH[place].format(quote_plus(what))
        return Step(title, [f"open {quote(url)}"])
    return None


def one(
    text: str, *, windows: bool = True, controls: bool = True, last_scroll=None, now=None, app: str | None = None
) -> Step | None:
    """The step for one request, or None: the model plans it. `controls`: the
    client closes and arranges windows by name (`windows.control`)."""
    s = clean(text)
    if not s or "\n" in s or len(s) > 1000:
        return None
    if windows:
        for keys, rx in _KEYS_RX:
            if rx.match(s):
                if keys == ("option", "tab"):
                    return Step(text, ["press option+tab"])
                return Step(text, [_press(keys)])
        if _CLEAR.match(s):
            return Step(text, ["press control+a", "press forwarddelete"])
        if controls and (m := _WINDOW.match(s)) is not None:
            verb, what = m[1].lower(), (m[2] or "").strip()
            verb = _WINDOW_VERB.get(verb, verb)
            if not what and verb == "close":
                return None  # a bare "close" or "quit" may mean anything
            what = re.sub(r"^(?:the|my)\s+|\s+(?:app|application|window|program)$", "", what, flags=re.I) or what
            if not what or _THIS_WINDOW.match(what):
                return Step(text, [f'open "{verb} window"'])
            if re.fullmatch(r"[\w .&+'-]{1,40}", what) and len(what.split()) <= 4 and not instant._TASKY.search(what):
                return Step(text, [f"open {quote(f'{verb} window {what}')}"])
            return None
        if controls and (m := _VOLUME.match(s)) is not None:
            said = m["n"].lower().replace("-", " ")
            n = int(said) if said.isdigit() else _NUMBERS.get(said)
            if n is not None and n <= 100:
                return Step(text, [f'open "volume {n}"'])
        if controls and (m := _SIZE.match(s)) is not None and not _NOT_A_WINDOW.search(m["what"]):
            what = re.sub(
                r"^(?:the|my)\s+|(?:'s)?\s+(?:app|application|window|program|screen|size)$", "", m["what"], flags=re.I
            )
            verb = "maximize" if _BIG.match(m["size"]) else "restore"
            if _THIS_WINDOW.match(m["what"]) or _THIS_WINDOW.match(what):
                return Step(text, [f'open "{verb} window"'])
            if re.fullmatch(r"[\w .&+'-]{2,40}", what) and len(what.split()) <= 3:
                return Step(text, [f"open {quote(f'{verb} window {what}')}"])
        if _SEND.match(s):
            return Step(text, ["press return"], name="send")
    if (m := _OPEN.match(s)) is not None and (step := _open(m[1], text, windows)) is not None:
        return step
    if (step := _search(s, text)) is not None:
        return step
    if (m := _TYPE.match(s) or _LITERAL.match(_spoken(text))) is not None:
        literal = _LITERAL.match(_spoken(text))
        body = (literal or m)[1].strip()  # "type thanks": courtesy words are text here
        quoted = instant._quoted(body)
        if quoted is None and (_COMPOSE.search(body) or _INTO.search(body)):
            return None
        return Step(text, [f"type {quote(quoted if quoted is not None else body)}"])
    intent = instant.match(s, last_scroll=last_scroll, now=now, platform="windows" if windows else None, app=app)
    if intent is not None:
        return Step(text, intent=intent)
    if (m := _CLICK.match(s)) is not None:
        what = m[2].strip().strip("\"'“”")
        if len(what) <= 60 and not re.match(r"^(?:it|this|that|here|there|and|for|until)$", what, re.I):
            kind = (m[1] or "").lower()
            return Step(
                text, name=what, button="right" if kind == "right" else "left", count=2 if kind == "double" else 1
            )
    return None


# ------------------------------------------------------------ several at once

# Where one sentence may hold two requests.
_JOINTS = re.compile(
    r"\s*(?:,\s*(?:and\s+)?(?:then\s+)?|\.\s+(?:and\s+)?(?:then\s+)?|\s+and\s+then\s+|\s+and\s+|\s+then\s+|;\s*)", re.I
)
_VERBS = (
    "open|launch|start|run|go|visit|show|bring|switch|close|quit|exit|kill|minimize|minimise|maximize|maximise|restore|"
    "search|google|look|find|play|pause|resume|stop|type|write|enter|dictate|click|tap|press|hit|select|choose|push|"
    "double|right|scroll|page|zoom|copy|cut|paste|save|undo|redo|print|delete|remove|erase|clear|send|submit|reply|"
    "answer|forward|move|drag|drop|rename|create|make|add|new|download|upload|install|uninstall|update|turn|set|"
    "change|switch|enable|disable|mute|unmute|increase|decrease|lower|raise|take|grab|read|summarize|summarise|"
    "translate|fill|book|order|buy|sign|log|connect|disconnect|check|uncheck|fix|edit|insert|replace|refresh|reload|"
    "back|next|previous|call|join|leave|share|record|schedule|remind|remember|explain|tell|give|put|use|do|finish|"
    "continue|repeat|again|compare|compose|draft|sort|filter|export|import|convert|sum|calculate|compute|count|"
    "highlight|bold|format|attach|mark|archive|pin|star|like|follow|subscribe|comment|post|publish|watch|listen|"
    "draw|sketch|circle|underline|outline|annotate|skip|shut|restart|lock|screenshot|unzip|extract|compress|try|keep|wait|get|help|describe|analyze|analyse|write"
)
_STARTS = re.compile(rf"^(?:{_VERBS})\b", re.I)


def parts(text: str) -> list[str]:
    """The separate requests in one sentence: cut only where the next piece
    starts with a verb, so "search for salt and pepper" stays one."""
    s = clean(text)
    out, start = [], 0
    for m in _JOINTS.finditer(s):
        if m.start() > start and _STARTS.match(clean(s[m.end() :])):
            out.append(s[start : m.start()])
            start = m.end()
    out.append(s[start:])
    return [p.strip() for p in out if p.strip()]


_PLAIN = re.compile(
    r"^(?:turn\s+(?:on|off)|switch\s+(?:on|off)|enable|disable|delete|rename|reply|forward|save|play|click|select|close|"
    r"create\s+a|make\s+a\s+new|mute|connect|disconnect|uninstall|empty|add)\b",
    re.I,
)
_POINTS_BACK = re.compile(
    r"\b(?:it|its|that|this|those|these|them|they|him|her|there|one|ones|again|same|instead|also|too)\b", re.I
)


_ON_SCREEN = re.compile(
    r"\b(?:this|that|these|those|the)\s+(?:\w+\s+)?(?:error|message|page|window|screen|picture|image|photo|text|table|chart|document|"
    r"article|email|mail|video|warning|dialog|code|site|website|product|one)\b|\b(?:on|in)\s+(?:my|the)\s+screen\b|\bsee here\b",
    re.I,
)


_NAMED_HERE = re.compile(r"\b(?:this|that)\s+(?:document|file|page|window|email|mail|tab|app|note|text)\b", re.I)


def is_about_the_screen(text: str) -> bool:
    """It asks about something that has to be looked at."""
    return bool(_ON_SCREEN.search(clean(text)))


_BARE = re.compile(
    r"^(?:(?:i\s+(?:want|need|would\s+like|am\s+looking)(?:\s+(?:you\s+)?to)?|i'm\s+looking|help\s+me(?:\s+to)?|let's|let\s+us|"
    r"search|look(?:ing)?|find|book|buy|order|get|choose|pick|apply|plan|go|for|me|us|on|the\s+(?:web|internet)|online)\s+)+"
    r"(?:an?\s+|some\s+|the\s+|my\s+)?(?:new\s+|good\s+|nice\s+|cheap\s+|better\s+|best\s+)*"
    r"(?:jobs?|work|internship|flights?|tickets?|trip|travel|holiday|vacation|hotels?|apartments?|flats?|house|room|car|"
    r"laptop|computer|phone|gifts?|presents?|doctor|dentist|lawyer|course|school|university|restaurant|movie|film|book|game)"
    r"(?:\s+(?:for\s+(?:me|us)|online|on\s+the\s+(?:web|internet)|please|now|today))*$|"
    r"^(?:(?:\u0623\u0631\u064a\u062f|\u0627\u0631\u064a\u062f|\u0627\u0628\u062d\u062b|\u0627\u0644\u0628\u062d\u062b|\u0623\u0628\u062d\u062b|\u0623\u0646|\u0644\u064a|\u0639\u0646|\u0639\u0644\u0649)\s+)+"
    r"(?:\u0648\u0638\u064a\u0641\u0629|\u0639\u0645\u0644|\u0634\u063a\u0644|\u0641\u0646\u062f\u0642|\u0631\u062d\u0644\u0629|\u0634\u0642\u0629|\u0633\u064a\u0627\u0631\u0629|\u0647\u062f\u064a\u0629|\u0647\u0627\u062a\u0641|\u062d\u0627\u0633\u0648\u0628)$",
    re.I,
)


def is_bare_wish(text: str) -> bool:
    """ "I want to search for a job": which one only the user can say."""
    return bool(_BARE.match(clean(text)))


_CONTROL = r"(?:button|icon|menu|switch|toggle|field|box|tab|arrow|slider|setting|option|link|key|symbol)s?"
_SHOWS = re.compile(
    r"\bshow\s+me\b(?:\s+[\w'-]+){0,5}?\s+(?:where|which|how)\b|"
    r"\bpoint\s+(?:me\s+)?(?:to|at|out)\b|\bpoint\s+(?:it|them|this|that)\s+out\b|"
    r"\bwith\s+an?\s+(?:[\w-]+\s+)?(?:drawing|arrow|circle|frame|sketch)\b|"
    r"\b(?:draw|put)\s+(?:me\s+)?an?\s+(?:[\w-]+\s+)?(?:arrow|box|circle|frame)\s+(?:around|to|at|over|next\s+to)\b|"
    r"^(?:circle|underline|outline|annotate|(?:frame|highlight|mark)(?=.*\bon\s+(?:the|my)\s+screen\b))\s+(?:the|this|that|all|every|each|my)\s+|"
    r"^(?:\u062d\u062f\u062f|\u0639\u0644\u0651?\u0645|\u0636\u0639 (?:\u062f\u0627\u0626\u0631\u0629|\u0639\u0644\u0627\u0645\u0629|\u062e\u0637))\s|"
    r"\bwhere\s+(?:do|should|can|must)\s+i\s+(?:click|press|tap|type|go|find)\b|"
    rf"\bwhere(?:'s|\s+is|\s+are)\s+(?:the\s+|my\s+)?(?:[\w-]+\s+){{0,4}}{_CONTROL}\b|"
    r"^(?:\u0623\u064a\u0646|\u0627\u064a\u0646|\u0648\u064a\u0646|\u0641\u064a\u0646)\s+(?:\u0623\u0636\u063a\u0637|\u0627\u0636\u063a\u0637|\u0632\u0631|\u0627\u0644\u0632\u0631)|"
    r"(?:\u0623\u0631\u0646\u064a|\u0627\u0631\u0646\u064a|\u0648\u0631\u064a\u0646\u064a|\u062f\u0644\u0646\u064a|\u0648\u0636\u062d \u0644\u064a)(?:\s+\S+){0,3}?\s+(?:\u0623\u064a\u0646|\u0627\u064a\u0646|\u0648\u064a\u0646|\u0641\u064a\u0646|\u0643\u064a\u0641)|"
    r"(?:\u0627\u0631\u0633\u0645|\u0623\u0634\u0631|\u0627\u0634\u0631)\s+(?:\S+\s+)?(?:\u0633\u0647\u0645|\u0625\u0637\u0627\u0631|\u0627\u0637\u0627\u0631|\u062f\u0627\u0626\u0631\u0629|\u0625\u0644\u0649|\u0627\u0644\u0649|\u0639\u0644\u0649)",
    re.I,
)
# "... and click it", "... then turn it on": that part is to be done.
_AND_DOES = re.compile(
    rf"(?:\band\b|\bthen\b|[,;.])\s*(?:then\s+|please\s+)*(?!(?:show|tell|explain|give|help|describe)\b)(?:{_VERBS})\b|"
    r"\s\u0648(?:\u0627\u0636\u063a\u0637|\u0623\u063a\u0644\u0642|\u0627\u063a\u0644\u0642|\u0627\u0641\u062a\u062d|\u0634\u063a\u0644|\u0627\u0643\u062a\u0628|\u0627\u062d\u0630\u0641)",
    re.I,
)


def only_shows(text: str) -> bool:
    """The user wants to see where something is or how it is done: asked to
    show the close button, a small model went and pressed it."""
    s = clean(text)
    return bool(_SHOWS.search(s)) and not _AND_DOES.search(s)


def is_plain(text: str) -> bool:
    """One clear thing to do on the computer, which needs no conversation to
    understand: the planner starts on it at once."""
    s = _NAMED_HERE.sub("the page", clean(text), count=1)  # on the screen, nothing said before
    return bool(_PLAIN.match(s)) and len(s.split()) <= 14 and not _PERSONAL.search(s) and not _POINTS_BACK.search(s)


def is_stop(text: str) -> bool:
    """Stop what is running, said in any of the usual ways."""
    return bool(_STOP.match(clean(text))) and not one(text)


def is_mute(text: str) -> bool:
    """Close the microphone."""
    return bool(_MUTE.match(clean(text)))


def redirects(text: str) -> bool:
    """Said while a task runs, it changes that task: "no, use Chrome"."""
    return bool(_REDIRECT.search(" ".join((text or "").split()).rstrip(" .!?")))


def plan(text: str, **context) -> list[Step]:
    """What runs at once, in order; a last step with `rest` is for the model.
    Empty: the model plans the whole request."""
    if context.get("windows", True) and context.get("controls", True):
        if language := health.asked(text):
            return [Step(text, health=language)]
        if (line := figures.asked(text) or figures.asked(clean(text))) is not None:
            return [Step(text, [line])]
    s = clean(text)
    if (m := _PLAY.match(s)) is not None:
        url = _SEARCH["youtube"].format(quote_plus(m["what"]))
        return [Step(text, [f"open {quote(url)}"]), Step(f"play the first video about {m['what']}", rest=True)]
    if (m := _INSTALL.match(s)) is not None:
        url = "https://apps.microsoft.com/search?query=" + quote_plus(m["what"])
        return [Step(text, [f"open {quote(url)}"]), Step(f"install {m['what']} from this page", rest=True)]
    if said := _say(text):
        return said
    if (told := answer(text)) is not None:
        return [Step(text, [f"say {quote(told)}"])]
    whole = one(text, **context)
    pieces = parts(text)
    if len(pieces) == 1:
        return [whole] if whole else []
    steps: list[Step] = []
    for i, piece in enumerate(pieces):
        step = one(piece, **context)
        # A name to click is found on the screen as it is then, which is
        # right here too: each step waits for the one before it.
        if step is None:
            if not steps:
                return []
            steps.append(Step(" and ".join(pieces[i:]), rest=True))
            return steps
        step.title = piece
        steps.append(step)
    return steps


# ------------------------------------------------------- was that for the agent?

_NAMED = re.compile(r"^(?:hey\s+|okay\s+|ok\s+|hi\s+)?(?:sky[\s-]*(?:rush|rash|brush)|free\s*fall)\b", re.I)
_ASKS = re.compile(
    r"^(?:can|could|would|will)\s+you\b|^(?:please)\b|^(?:i\s+(?:want|need)|i'?d\s+like|i\s+would\s+like)\s+(?:you\s+)?to\b|"
    r"^(?:let'?s)\s+\w+|\bplease$",
    re.I,
)
_QUESTION = re.compile(
    r"^(?:what(?:'s|\s+is|\s+are|\s+does|\s+do)|where\s+is|how\s+(?:do\s+i|much|many|can\s+i)|who\s+is|which)\b.*"
    r"\b(?:screen|page|window|here|this|open|email|message|file|folder|tab|document|table|time|date|weather)\b",
    re.I,
)
# A verb alone starts plenty of ordinary sentences ("call me when you get
# home", "stop it, Adam"); these openings are talk between people.
_TALK = re.compile(
    r"^(?:go\s+(?:on|home|away)|look\s+(?:at\s+(?:him|her|them|you)|i\b|you\b)|call\s+me\b|tell\s+(?:him|her|them)\b|"
    r"give\s+(?:him|her|them|me\s+a\s+(?:second|minute|moment|break))\b|like\s+(?:i|you|we|a|the|that|this|it)\b|"
    r"right\s+(?:so|now|yeah)\b|back\s+(?:in|then|when)\b|next\s+(?:week|month|year|time|day)\b|"
    r"use(?:d)?\s+to\b|make\s+sense\b|leave\s+me\b|keep\s+(?:in\s+touch|it\s+up)\b|take\s+care\b|wait\s+(?:for\s+me|a)\b|"
    r"try\s+again\s+later\b|set\s+(?:of|up\s+by)\b|check\s+(?:this|it)\s+out\b|get\s+(?:out|lost|well|it)\b|"
    r"do\s+(?:you|we|they|i)\b|post\s+(?:malone|office)\b|help\s+(?:yourself|wanted)\b)",
    re.I,
)
MAX_OPEN_WORDS = 45


def is_request(text: str) -> bool:
    """Said to the agent while the microphone is always open: it starts like a
    request, names the agent, asks politely, or asks about the screen."""
    raw = " ".join((text or "").split())
    if _NAMED.match(raw) or re.search(r"[\u0600-\u06ff]", raw):
        return True  # other languages are not judged here
    s = clean(raw)
    if not s:
        return False
    if one(raw) is not None or _say(raw) or answer(raw):
        return True
    if health.asked(raw) or figures.subject(s) is not None:
        return True
    if _ASKS.search(raw) and len(s.split()) >= 2:
        return True
    if len(raw.split()) > MAX_OPEN_WORDS or _TALK.match(s):
        return False
    return bool(_QUESTION.match(s)) or (bool(_STARTS.match(s)) and len(s.split()) >= 2)


_DANGLING = re.compile(
    r"(?:^|\s)(?:and|then|to|the|a|an|my|on|in|into|for|with|of|at|from|open|type|write|search|search\s+for|click|"
    r"click\s+on|go\s+to|close|launch|select|press|find|look\s+up)$",
    re.I,
)


def unfinished(text: str) -> bool:
    """The user paused in the middle: the rest comes with the next words."""
    s = re.sub(r"[\s.,!?…-]+$", "", (text or "").strip())
    return bool(s) and bool(_DANGLING.search(s)) and one(text) is None


# ------------------------------------------------------------ names on the screen


def _words(name: str) -> str:
    return " ".join(re.sub(r"[^\w]+", " ", (name or "").lower()).split())


_PRESSABLE = ("button", "link", "menuitem", "tab", "checkbox", "radio", "item", "combobox", "field", "switch", "cell")


def find(elements: list[dict], name: str) -> dict | None:
    """The element the user named: the exact name first, then a name that
    starts with it, then one that holds it. A name that fits several equally
    well is the one nearest the top left only when the names are the same;
    otherwise None, and the model looks at the screen."""
    want = _words(name)
    if not want:
        return None
    ranked: list[tuple[tuple, dict]] = []
    for el in elements:
        if el.get("enabled") is False or el.get("w", 0) <= 0 or el.get("h", 0) <= 0:
            continue
        names = [_words(str(el.get(k) or "")) for k in ("title", "label", "placeholder")]
        names = [n for n in names if n]
        if want in names:
            rank = 0
        elif any(n.startswith(want + " ") for n in names):
            rank = 1
        elif len(want) >= 4 and any(f" {want} " in f" {n} " and len(n) <= len(want) + 40 for n in names):
            rank = 2
        else:
            continue
        role = str(el.get("role") or "").lower()
        ranked.append(((rank, 0 if any(r in role for r in _PRESSABLE) else 1), {**el, "_name": names[0]}))
    if not ranked:
        return None
    best = min(k for k, _ in ranked)
    top = [el for k, el in ranked if k == best]
    if len({el["_name"] for el in top}) > 1:
        return None
    return min(top, key=lambda el: (el["y"], el["x"]))
