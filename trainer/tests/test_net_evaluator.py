import numpy as np
import pytest
import torch

from c4_trainer.convolutional_net import ConvolutionalNet
from c4_trainer.net_evaluator import net_evaluator


def test_the_value_is_the_chance_to_win_minus_that_to_lose() -> None:
    torch.manual_seed(0)
    net = ConvolutionalNet(channels=8, blocks=1)
    planes = np.random.default_rng(0).integers(2, size=(5, 3, 6, 7)).astype(np.float32)
    with net_evaluator(net) as evaluate:
        policy, value = evaluate(planes)
    net.eval()
    with torch.no_grad():
        output = net(torch.from_numpy(planes))
    np.testing.assert_allclose(policy, output.policy.numpy(), rtol=1e-5)
    win, _, loss = np.exp(output.result.log_softmax(dim=1).numpy()).T
    np.testing.assert_allclose(value, win - loss, atol=1e-6)


def test_the_net_goes_back_to_its_mode() -> None:
    net = ConvolutionalNet(channels=8, blocks=1)
    for training in (True, False):
        net.train(training)
        with net_evaluator(net):
            assert not net.training
        assert net.training is training


def test_the_net_goes_back_to_its_mode_after_an_error() -> None:
    net = ConvolutionalNet(channels=8, blocks=1)
    with pytest.raises(ValueError, match="broken"), net.playing():
        raise ValueError("broken")
    assert all(module.training for module in net.modules())
