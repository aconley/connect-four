import torch

# The nets in the tests are so small that more threads only make them slower, most of
# all on a busy machine.
torch.set_num_threads(1)
