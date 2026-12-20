"""Speech on this computer: the short window, answers that go round in circles,
the automatic choice between two models, and the name languages go by."""

import numpy as np
import pytest

from skyrush.audio import local_speech, whisper_fast
from skyrush.audio.stt import OpenAITranscription


def test_long_speech_is_cut_where_it_is_quiet_and_nothing_is_lost():
    rate = whisper_fast.RATE
    wave = np.random.default_rng(1).normal(0, 0.3, 14 * rate).astype(np.float32)
    wave[6 * rate : 6 * rate + rate // 2] = 0  # a pause
    parts = list(whisper_fast.pieces(wave))
    assert all(len(p) <= whisper_fast.WINDOW_S * rate for p in parts)
    assert np.array_equal(np.concatenate(parts), wave)
    assert 6 * rate <= len(parts[0]) <= 6.5 * rate, "in the pause"
    assert list(whisper_fast.pieces(np.zeros(100, np.float32))) == []


@pytest.mark.parametrize(
    "tokens, more", [([5, 6, 7], 0), ([9, 1, 2, 1, 2, 1, 2], 4), ([3] * 5, 4), ([3, 3, 3], 0), ([], 0)]
)
def test_what_is_said_again_and_again_is_noticed(tokens, more):
    assert whisper_fast.repeats(tokens) == more


def test_a_model_built_differently_is_left_as_it_is():
    model = bytearray(b"nothing like it" * 50)
    before = bytes(model)
    assert whisper_fast.shortened(model) is False and bytes(model) == before


class Heard:
    def __init__(self, spec):
        self.spec, self.sure = spec, True
        self.text = "open chrome" if spec == local_speech.QUICK else "افتح كروم"

    def transcribe(self, pcm, rate, hint=""):
        Heard.asked.append(self.spec)
        return self.text


@pytest.fixture
def both(monkeypatch):
    Heard.asked = []
    monkeypatch.setattr(local_speech, "Model", Heard)
    monkeypatch.setattr(local_speech, "problem", lambda spec: None)
    return local_speech.Both()


def test_automatic_asks_the_careful_model_only_when_the_quick_one_is_not_sure(both):
    assert both.transcribe(b"", 16000) == "open chrome" and Heard.asked == [local_speech.QUICK]
    both.quick.sure = False
    assert both.transcribe(b"", 16000) == "افتح كروم" and Heard.asked[-1] == local_speech.CAREFUL
    Heard.asked.clear()
    assert both.transcribe(b"", 16000, "ar") == "افتح كروم" and Heard.asked == [local_speech.CAREFUL]


def test_words_whisper_makes_out_of_silence_are_dropped(both):
    both.quick.sure, both.careful.text = False, "Thank you."
    assert both.transcribe(b"", 16000) == ""


def test_the_language_goes_by_the_name_the_model_knows():
    def form(model):
        return OpenAITranscription(model, None, "http://x", language="ar").form()

    assert form("gpt-transcribe")["languages[]"] == "ar" and "language" not in form("gpt-transcribe")
    assert form("whisper-1")["language"] == "ar"
