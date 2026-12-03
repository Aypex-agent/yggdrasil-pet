"""Key a flat-backdrop RGB image: bird pixels are those unlike the corners."""
from __future__ import annotations

import numpy as np

KEY_DIST = 55  # RGB L1 distance from the backdrop that counts as bird


def key(img: np.ndarray) -> np.ndarray:
    """Boolean bird mask of an (H, W, 3) int array, against the mean of its four corners."""
    img = img.astype(int)
    corners = np.array([img[4, 4], img[4, -5], img[-5, 4], img[-5, -5]]).mean(0)
    return np.abs(img - corners).sum(-1) > KEY_DIST
