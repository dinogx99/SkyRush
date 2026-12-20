"""Things that can be drawn on the screen at once, by name: "a thumbs up", "a
red circle", "قلب". The client has the lines of plain shapes and of every
symbol of the system's font, so one word is enough and no model has to find
the points of a hand.

    find("thumbs up")   -> "👍"
    find("a house")     -> "🏠"
    find("circle")      -> "circle"     a plain shape, drawn as lines
    asked("draw a red heart on the screen") -> 'figure "heart" color=red'
"""

from __future__ import annotations

import functools
import re
import unicodedata

# Plain shapes the client draws as lines (overlay/figures.rs).
SHAPES = (
    "circle", "square", "rectangle", "triangle", "diamond", "pentagon", "hexagon", "star", "line", "arrow", "check",
    "cross", "plus", "heart", "spiral", "wave",
)  # fmt: skip
NAMES = {
    "like": "👍", "a like": "👍", "thumbs up": "👍", "thumb up": "👍", "thumb": "👍", "like hand": "👍", "like button": "👍",
    "dislike": "👎", "thumbs down": "👎", "ok": "👌", "okay": "👌", "ok hand": "👌", "peace": "✌", "victory": "✌",
    "hand": "✋", "fist": "✊", "wave hand": "👋", "waving hand": "👋", "clap": "👏", "handshake": "🤝", "muscle": "💪",
    "smile": "😊", "smiley": "😊", "smiley face": "😊", "happy face": "😊", "face": "😊", "sad face": "😢", "laugh": "😂",
    "angry face": "😠", "wink": "😉", "kiss": "💋", "eye": "👁", "eyes": "👀", "sun": "🌞", "moon": "🌙", "cloud": "☁",
    "rain": "🌧", "snow": "❄", "snowflake": "❄", "snowman": "⛄", "rainbow": "🌈", "lightning": "⚡", "fire": "🔥", "flame": "🔥",
    "flower": "🌸", "rose": "🌹", "tree": "🌳", "palm": "🌴", "leaf": "🍃", "house": "🏠", "home": "🏠", "car": "🚗",
    "bus": "🚌", "truck": "🚚", "bike": "🚲", "bicycle": "🚲", "plane": "✈", "airplane": "✈", "ship": "🚢", "boat": "⛵",
    "rocket": "🚀", "cat": "🐱", "dog": "🐶", "bird": "🐦", "fish": "🐟", "horse": "🐴", "lion": "🦁", "bear": "🐻",
    "rabbit": "🐰", "butterfly": "🦋", "bee": "🐝", "camel": "🐪", "apple": "🍎", "banana": "🍌", "pizza": "🍕", "cake": "🎂",
    "coffee": "☕", "tea": "🍵", "gift": "🎁", "balloon": "🎈", "crown": "👑", "trophy": "🏆", "medal": "🏅", "ball": "⚽",
    "football": "⚽", "basketball": "🏀", "guitar": "🎸", "music": "🎵", "note": "🎵", "camera": "📷", "phone": "📱",
    "computer": "💻", "laptop": "💻", "lamp": "💡", "bulb": "💡", "light bulb": "💡", "idea": "💡", "book": "📖", "pen": "🖊",
    "pencil": "✏", "key": "🔑", "lock": "🔒", "bell": "🔔", "clock": "⏰", "money": "💰", "robot": "🤖", "ghost": "👻",
    "skull": "💀", "alien": "👽", "baby": "👶", "man": "👨", "woman": "👩", "person": "🧍", "family": "👪", "earth": "🌍",
    "globe": "🌍", "world": "🌍", "flag": "🚩", "target": "🎯", "diamond ring": "💍", "ring": "💍", "umbrella": "☂",
    "oval": "circle", "check mark": "check", "checkmark": "check", "tick": "check", "x": "cross",
}  # fmt: skip
ARABIC = {
    "لايك": "👍", "إعجاب": "👍", "اعجاب": "👍", "علامة إعجاب": "👍", "يد إعجاب": "👍", "يد لايك": "👍", "إبهام": "👍",
    "دائرة": "circle", "مربع": "square", "مستطيل": "rectangle", "مثلث": "triangle", "نجمة": "star", "قلب": "heart",
    "خط": "line", "سهم": "arrow", "علامة صح": "check", "صح": "check", "علامة خطأ": "cross", "خطأ": "cross", "معين": "diamond",
    "حلزون": "spiral", "موجة": "wave", "يد": "✋", "وجه": "😊", "ابتسامة": "😊", "وجه مبتسم": "😊", "وجه حزين": "😢",
    "شمس": "🌞", "قمر": "🌙", "سحابة": "☁", "مطر": "🌧", "نار": "🔥", "وردة": "🌹", "زهرة": "🌸", "شجرة": "🌳", "نخلة": "🌴",
    "بيت": "🏠", "منزل": "🏠", "سيارة": "🚗", "طائرة": "✈", "سفينة": "🚢", "صاروخ": "🚀", "قطة": "🐱", "قط": "🐱", "كلب": "🐶",
    "عصفور": "🐦", "طائر": "🐦", "سمكة": "🐟", "حصان": "🐴", "أسد": "🦁", "جمل": "🐪", "فراشة": "🦋", "تفاحة": "🍎", "موزة": "🍌",
    "قهوة": "☕", "هدية": "🎁", "تاج": "👑", "كأس": "🏆", "كرة": "⚽", "هاتف": "📱", "حاسوب": "💻", "مصباح": "💡", "كتاب": "📖",
    "قلم": "✏", "مفتاح": "🔑", "قفل": "🔒", "جرس": "🔔", "ساعة": "⏰", "روبوت": "🤖", "عين": "👁", "علم": "🚩", "هدف": "🎯",
    "خاتم": "💍", "مظلة": "☂", "الأرض": "🌍",
}  # fmt: skip
COLORS_AR = {
    "أحمر": "red", "حمراء": "red", "أزرق": "blue", "زرقاء": "blue", "أخضر": "green", "خضراء": "green", "أصفر": "yellow",
    "صفراء": "yellow", "برتقالي": "orange", "برتقالية": "orange", "بنفسجي": "purple", "بنفسجية": "purple", "وردي": "pink",
    "وردية": "pink", "أبيض": "white", "بيضاء": "white", "أسود": "black", "سوداء": "black",
}  # fmt: skip
_COLORS = "red|orange|yellow|green|mint|teal|cyan|blue|indigo|purple|pink|brown|gray|white|black"
_RANGES = ((0x2600, 0x27C0), (0x1F300, 0x1F650), (0x1F680, 0x1F700), (0x1F900, 0x1FAF9))


@functools.lru_cache(1)
def _symbols() -> list[tuple[str, frozenset[str]]]:
    """Every symbol with the words of its name, shortest name first."""
    out = []
    for a, b in _RANGES:
        for code in range(a, b):
            name = unicodedata.name(chr(code), "")
            if name and not re.search(r"PLAYING CARD|CHESS|DOMINO|MODIFIER|SELECTOR|DINGBAT", name):
                out.append((chr(code), name))
    out.sort(key=lambda s: len(s[1]))
    return [(c, frozenset(re.split(r"[ -]", n.lower()))) for c, n in out]


def is_symbol(text: str) -> bool:
    c = (text or "").strip()[:1]
    return bool(c) and (any(a <= ord(c) < b for a, b in _RANGES) or c in "⌚⌛⏰⏱⏳☕✈")


@functools.lru_cache(256)
def find(name: str) -> str | None:
    """The shape or symbol of that name, or None."""
    s = " ".join((name or "").strip().strip(".!؟?\"'").split())
    if is_symbol(s):
        return s
    low = re.sub(r"^(?:an?|the|some|my)\s+", "", s.lower())
    low = re.sub(r"\s+(?:sign|symbol|icon|emoji|shape|picture|drawing)$", "", low)
    if low in SHAPES:
        return low
    if low in NAMES:
        return NAMES[low]
    plain = re.sub(r"^(?:علامة|رسمة|شكل|صورة|رمز|يد)\s+", "", s)
    for word in (s, plain, plain.removeprefix("ال")):
        if word in ARABIC:
            return ARABIC[word]
    words = frozenset(w.removesuffix("s") if len(w) > 4 else w for w in re.findall(r"[a-z]+", low))
    if not words or len(words) > 3 or not low.isascii():
        return None
    return next((c for c, of in _symbols() if words <= of), None)


_ON_SCREEN = (
    r"(?:\s+(?:here|for\s+me|(?:on|over|onto|across)\s+(?:the|my|your)?\s*(?:screen|desktop|display|monitor)))*"
)
_DRAW = re.compile(
    rf"^(?:draw|sketch|paint|doodle)\s+(?:me\s+)?(?:(?:an?|the|some)\s+)?(?:(?:big|large|huge|small|little|nice|beautiful|simple)\s+)*"
    rf"(?:(?P<color>{_COLORS})\s+)?(?P<what>.+?){_ON_SCREEN}$",
    re.I,
)
_DRAW_AR = re.compile(
    r"^(?:من فضلك\s+)?(?:ارسم|أرسم|إرسم|ارسمي)\s+(?:لي\s+)?(?P<what>.+?)"
    r"(?:\s+(?:هنا|(?:على|فوق|في)\s+(?:ال)?(?:شاشة|شاشتي|سطح المكتب|سكرين)))*(?:\s+من فضلك)?$"
)
_IN_AN_APP = re.compile(
    r"\b(?:in|into|with|using|on)\s+(?:the\s+|a\s+|my\s+)?(?:paint|word|excel|photoshop|canva|figma|whiteboard|notepad|powerpoint|"
    r"document|page|slide|canvas|app|onenote)\b|(?:في|داخل|باستخدام)\s+(?:برنامج|الرسام|بينت|وورد|كانفا)",
    re.I,
)
_ABOUT = re.compile(
    r"\b(?:around|next\s+to|under|beside|between|from|to|at|near|over|pointing|where|that|which|this)\b|"
    r"(?:حول|بجانب|تحت|بين|عند|إلى|يشير)",
    re.I,
)
_WIPE = re.compile(
    r"^(?:(?:clear|erase|remove|wipe|delete|hide)\s+(?:(?:all\s+)?(?:the|your|this|that|my)\s+)?"
    r"(?:drawings?|sketch(?:es)?|marks?|lines?|shapes?|pictures?|annotations?)(?:\s+(?:on|from)\s+(?:the|my)\s+screen)?|"
    r"(?:امسح|احذف|أزل|ازل|اخف|أخف)\s+(?:كل\s+)?(?:الرسم|الرسمة|الرسومات|الخطوط|الأشكال|العلامات)(?:\s+من\s+الشاشة)?)$",
    re.I,
)


def subject(text: str) -> tuple[str, str] | None:
    """(what, colour) of a request to draw on the screen, or None: no such
    request, one for an app, or one about a place on the screen."""
    s = " ".join((text or "").split()).strip(" .!،,")
    if len(s) > 300 or _IN_AN_APP.search(s):
        return None
    if m := _DRAW.match(s):
        what, color = m["what"], (m["color"] or "").lower()
    elif m := _DRAW_AR.match(s):
        what, color = m["what"], ""
        last = what.split()[-1]
        if last in COLORS_AR and " " in what:
            what, color = what.rsplit(None, 1)[0], COLORS_AR[last]
    else:
        return None
    return None if _ABOUT.search(what) else (what.strip(), color)


def asked(text: str) -> str | None:
    """The draw line for a request that needs no model, or None."""
    from .commands import quote

    s = " ".join((text or "").split()).strip(" .!،,")
    if _WIPE.match(s):
        return "clear"
    if (wants := subject(s)) is None or (figure := find(wants[0])) is None:
        return None
    return f"figure {quote(figure)}" + (f" color={wants[1]}" if wants[1] else "")
