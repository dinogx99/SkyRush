"""Whisper with a short window.

Whisper always reads 30 seconds, also for a request of two: 4 s on a laptop
for "stop". Its encoder is written for exactly that length. This makes a copy
in memory written for 8 s (the fixed sizes and the table of positions are
shortened), which reads a request in 1 to 1.5 s with the same words. The file
on the disk stays as it was checked. Longer speech is cut where it is quiet.

A model file that is not built like the one this was made for is left alone,
and Whisper then reads its 30 s as before.
"""

from __future__ import annotations

from pathlib import Path

FULL, WIDTH = 1500, 1280  # Whisper large: positions (20 ms each), numbers per position
WINDOW_S = 8
RATE = 16_000
_TABLE = b"embed_positions.weightJ"


def _two(n: int) -> bytes:
    return bytes([n & 127 | 128, n >> 7])  # a protobuf number of two bytes


def _four(n: int) -> bytes:
    return bytes([n & 127 | 128, n >> 7 & 127 | 128, n >> 14 & 127 | 128, n >> 21])


def shortened(model: bytearray, seconds: int = WINDOW_S) -> bool:
    """Rewrite the encoder in `model` for `seconds`, every field in its old
    length. False (nothing changed): it is not built as expected."""
    short = seconds * 50
    size = FULL * WIDTH * 4
    head = model.find(_TABLE + _four(size))
    if head < 0:
        return False
    data = head + len(_TABLE) + 4
    rows = model.rfind(b"\x08" + _two(FULL), head - 14, head)  # the table's own height
    sizes, at = [], 0
    while (at := model.find(FULL.to_bytes(8, "little"), at)) >= 0:
        sizes.append(at)
        at += 8
    # Four in each of the 32 layers, each after "as many as there are" (-1).
    if rows < 0 or len(sizes) != 128 or any(model[i - 8 : i] != b"\xff" * 8 for i in sizes):
        return False
    for i in sizes:
        model[i : i + 8] = short.to_bytes(8, "little")
    for full, new in ((FULL, short), (2 * FULL, 2 * short)):
        at = 0
        while (at := model.find(b"\x0a\x03\x08" + _two(full), at)) >= 0:
            model[at + 3 : at + 5] = _two(new)
            at += 5
    model[rows + 1 : rows + 3] = _two(short)
    keep = short * WIDTH * 4
    model[data - 4 : data] = _four(keep)
    rest = size - keep  # becomes an empty note, so that nothing behind it moves
    model[data + keep : data + size] = b"\x62" + _four(rest - 5) + bytes(rest - 5)
    return True


def pieces(wave, seconds: float = WINDOW_S):
    """`wave` in parts that fit the window, cut where it is quietest."""
    import numpy as np

    longest, step = int((seconds - 0.2) * RATE), RATE // 50
    while len(wave) > longest:
        tail = wave[longest // 2 : longest]
        tail = tail[: len(tail) // step * step].reshape(-1, step)
        loud = np.convolve(np.abs(tail).mean(axis=1), np.ones(5) / 5, "same")
        cut = longest // 2 + int(loud.argmin()) * step + step // 2
        yield wave[:cut]
        wave = wave[cut:]
    if len(wave) >= RATE // 10:
        yield wave


def repeats(tokens: list[int]) -> int:
    """How many tokens at the end only say again what was said: a short sound
    sometimes became "Stop! Stop! Stop!" without an end."""
    for size in range(1, 31):
        times = 5 if size == 1 else 3
        tail = tokens[-size * times :]
        if len(tail) == size * times and all(tail[i] == tail[i % size] for i in range(len(tail))):
            return size * (times - 1)
    return 0


def load(kind: str, folder: Path, variant: str, options):
    """(the model as onnx_asr loads it, whether it reads the short window)."""
    import onnx_asr
    import onnxruntime as ort
    from onnx_asr.models import whisper

    original, short = whisper.create_onnx_session, False

    def session(path, onnx_options, *rest, **more):
        nonlocal short
        if "encoder" in Path(path).name:
            model = bytearray(Path(path).read_bytes())
            if shortened(model):
                try:
                    made = ort.InferenceSession(bytes(model), options, providers=["CPUExecutionProvider"])
                    short = True
                    return made
                except Exception:  # a runtime that reads it otherwise: the whole window then
                    pass
            del model
        return original(path, onnx_options, *rest, **more)

    whisper.create_onnx_session = session
    try:
        asr = onnx_asr.load_model(
            kind, str(folder), quantization=variant, sess_options=options, providers=["CPUExecutionProvider"]
        )
    finally:
        whisper.create_onnx_session = original
    _guard(asr.asr, short)
    return asr, short


def _guard(model, short: bool) -> None:
    """Cut the sound to the window, and end an answer that goes round in circles."""
    import numpy as np

    look, window, most = model._preprocessor, WINDOW_S * 100, [448]

    def preprocessor(waves, lengths):
        features, n = look(waves, lengths)
        # Nobody says more than 14 tokens in a second.
        most[0] = 16 + int(14 * max(lengths) / RATE)
        return (np.ascontiguousarray(features[:, :, :window]) if short else features), n

    # `_preprocessor` may be made on first use: the instance's own one wins.
    model.__dict__["_preprocessor"] = preprocessor

    def decoding(sound, tokens, max_length=448):
        state, start = model._create_state(), tokens.shape[-1]
        for _ in range(start, min(max_length, start + most[0])):
            logits, state = model._decode(tokens, state, sound)
            following = logits[:, -1].argmax(axis=-1)
            tokens = np.hstack((tokens, following[:, None]))
            if (following == model._eos_token_id).all():
                break
            if start > 1 and (n := repeats(tokens[0, start:].tolist())):
                tokens = tokens[:, :-n]
                break
        return tokens

    model._decoding = decoding
