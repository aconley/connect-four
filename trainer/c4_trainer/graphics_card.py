"""Makes the nets faster on a graphics card, in two ways that belong together.

- **16-bit numbers.** Cards do the big multiplications of a net much faster with 16 bits for
  each number than with the usual 32 (`use_16_bits_if_cuda`).
- **Compiling.** PyTorch turns the many small steps of a net into fewer, larger ones
  (`compile_if_cuda`).

In a test on a rented card, both together made the nets learn 1.7 times as fast. The
convolutional net also judged positions twice as fast, but a transformer only 1.15 times.
With 16 bits and without compiling, the transformer even got slower at judging.

This is only for NVIDIA cards, which PyTorch calls `cuda`, because long runs need one. On a
CPU, compiling made the nets only a little faster in a test, and 16-bit numbers are fast only
on some processors. We haven't tried either on a Mac's graphics card.
"""

import torch

from c4_trainer.net import PositionNet


def compile_if_cuda(net: PositionNet) -> None:
    """Compiles `net` if it is on a card. Its weights and their names stay the same.

    That happens when the net is used for the first time, and takes about half a minute in
    all. So training does this, but `c4_trainer.grade` doesn't.
    """
    if _device_of(net).type == "cuda":
        # The search asks about more or fewer positions every time. PyTorch notices that the
        # number changes, and compiles once more for any number, not for each new one.
        net.compile()


def use_16_bits_if_cuda(net: PositionNet) -> torch.autocast:
    """For a `with` block in which the net uses 16-bit numbers, if it is on a card.

    The weights keep 32 bits, so that they can still change in small steps. PyTorch also
    keeps 32 bits where 16 would be too few, such as in the losses.
    """
    # Of the two kinds of 16-bit numbers, this one has the same range as 32-bit ones and
    # only fewer digits, so training needs no special care.
    device = _device_of(net).type
    return torch.autocast(device, dtype=torch.bfloat16, enabled=device == "cuda")


def _device_of(net: PositionNet) -> torch.device:
    return next(net.parameters()).device
