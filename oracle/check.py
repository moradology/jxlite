# /// script
# dependencies = ["imagecodecs==2026.11.11", "numpy==2.5.5"]
# ///
"""Decode real Rust outputs with libjxl, including non-square group boundaries."""

import subprocess
import tempfile
from pathlib import Path

import imagecodecs as ic
import numpy as np

assert ic.jpegxl_version() == "libjxl 0.13.0", ic.jpegxl_version()
# The quality table is independent of the encoder's quant_step implementation.
LIMITS = {0: 0, 1: 16, 75: 3, 85: 2, 100: 0}
maxima = {}
with tempfile.TemporaryDirectory() as work:
    subprocess.run(
        ["cargo", "run", "--example", "oracle", "--", work], check=True
    )
    files = sorted(Path(work).glob("*.jxl"))
    assert len(files) == 221
    for path in files:
        width, height, pattern, kind, *mode = path.stem.split("-")
        shape = (int(height), int(width))
        actual = ic.jpegxl_decode(path.read_bytes(), numthreads=1)
        raw = path.with_suffix(".raw")
        if kind != "u8":
            expected = np.fromfile(
                raw, {"u12": "<u2", "u16": "<u2", "f16": "<f2", "f32": "<f4"}[kind]
            ).reshape(shape)
            assert actual.shape == shape, path.name
            assert (
                actual.dtype == expected.dtype
                and actual.tobytes() == expected.tobytes()
            ), path.name
            continue
        c, q = map(int, mode)
        expected = np.fromfile(raw, np.uint8).reshape(*shape, c)
        if c == 1:
            actual = actual[..., None]
        assert actual.shape == expected.shape and actual.dtype == np.uint8, path.name
        if c in (2, 4):
            np.testing.assert_array_equal(
                actual[..., -1], expected[..., -1], err_msg=path.name
            )
            # The oracle uses interleaved or empty encoders for alpha streams.
            transparent = expected[..., -1] == 0
            np.testing.assert_array_equal(
                actual[..., :-1][transparent], 0, err_msg=path.name
            )
            expected[transparent, :-1] = 0
        err = np.abs(actual.astype(int) - expected).max(axis=(0, 1))
        maxima[c, q] = np.maximum(maxima.get((c, q), 0), err)
        assert np.all(err <= LIMITS[q]), (path.name, err)
for key, err in sorted(maxima.items()):
    print("channels, quality (0=lossless)", key, "max error", err)
print(len(files), "streams checked")
