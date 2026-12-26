#!/usr/bin/env python3
"""Prepares the network that removes noise.

Reads DPDFNet-2 for 48 kHz as Ceva has published it, and writes its weights in the order in
which `crates/lanlah-hush` reads them. This only has to be done again when there is a newer
network.

    pip install numpy onnx
    curl -LO https://huggingface.co/Ceva-IP/DPDFNet/resolve/main/onnx/dpdfnet2_48khz_hr.onnx
    python scripts/hush.py dpdfnet2_48khz_hr.onnx crates/lanlah-hush/src/dpdfnet2.bin

Large tables have 8 bits for every weight, and a scale for every output. Everything else has 16
bits. Nobody can hear or measure a difference, and it takes a quarter of the room.
"""

import sys

import numpy as np
import onnx
from onnx import numpy_helper


class Writer:
    """Goes through the network from the beginning to the end."""

    def __init__(self, model):
        self.known = {one.name: numpy_helper.to_array(one) for one in model.graph.initializer}
        self.about = {one.key: one.value for one in model.metadata_props}
        self.nodes = [node for node in model.graph.node if self.weights(node, 9)]
        self.place = 0
        self.out = bytearray()

    def weights(self, node, least=1):
        found = [self.known[name] for name in node.input if name in self.known]
        return [one for one in found if one.size >= least]

    def take(self, kind):
        """The weights of the next node that has any."""
        node = self.nodes[self.place]
        self.place += 1
        assert node.op_type == kind, f"{node.op_type} instead of {kind} at {self.place}"
        return self.weights(node)

    def exact(self, numbers, *shape):
        """Numbers of 16 bits."""
        numbers = np.asarray(numbers, dtype=np.float32)
        assert numbers.shape == shape, f"{numbers.shape} instead of {shape}"
        half = numbers.astype("<f2")
        assert np.isfinite(half).all()
        self.out += half.tobytes()

    def small(self, table):
        """A table from inputs to outputs with 8 bits for every weight."""
        largest = np.maximum(np.abs(table).max(axis=0), 1e-4).astype("<f2")
        self.out += largest.tobytes()
        steps = np.round(table / largest * 127)
        assert np.abs(steps).max() <= 128
        self.out += np.clip(steps, -127, 127).astype(np.int8).tobytes()

    # --- Parts -------------------------------------------------------------------

    def blocks(self, table, inputs, outputs):
        """From every input to 64 outputs at once."""
        assert table.shape == (outputs, inputs)
        for first in range(0, outputs, 64):
            self.small(table[first : first + 64].T)

    def linear(self, table, bias):
        self.blocks(table, table.shape[1], 64)
        self.exact(bias, 64)

    def bias(self, count):
        (numbers,) = self.take("Add")
        self.exact(numbers.ravel(), count)

    def norm(self):
        for numbers in self.take("LayerNormalization"):
            self.exact(numbers, 64)

    def gru(self, new, old, new_bias, old_bias, size, order=(0, 1, 2)):
        """What is forgotten, what is kept, and what is new."""
        for table in (new, old):
            for part in order:
                self.blocks(table[size * part : size * (part + 1)], size, size)
        for bias in (new_bias, old_bias):
            for part in order:
                self.exact(bias[size * part : size * (part + 1)], size)

    def onwards(self, size):
        new, new_bias = self.take("Gemm")
        old, old_bias = self.take("Gemm")
        self.gru(new, old, new_bias, old_bias, size)

    def dual(self):
        new, old, bias, start = self.take("GRU")
        assert not start.any(), "it begins with something"
        for way in range(2):
            both = bias[way][:192], bias[way][192:]
            self.gru(new[way], old[way], *both, 64, (1, 0, 2))
        (table,) = self.take("MatMul")
        self.blocks(table.T, 128, 64)
        self.bias(64)
        self.norm()
        self.onwards(64)
        self.linear(*self.take("Gemm"))
        self.norm()

    def groups(self, count, inputs, outputs):
        (tables,) = self.take("MatMul")
        assert tables.shape == (count, inputs, outputs)
        for table in tables:
            self.small(table)
        self.bias(count * outputs)

    def across(self):
        (table,) = self.take("Conv")
        self.exact(table[:, 0, 0].T, 3, 64)

    def point(self):
        table, bias = self.take("Conv")
        self.linear(table[:, :, 0, 0], bias)

    def path(self):
        scale, bias = self.take("Conv")
        self.exact(scale.ravel(), 64)
        self.exact(bias, 64)

    # --- Everything --------------------------------------------------------------

    def run(self):
        (scale,) = self.take("Div")
        self.exact(scale.ravel(), 481)
        for name, count in (("erb_norm_init", 481), ("spec_norm_init", 96)):
            self.exact([float(value) for value in self.about[name].split(",")], count)

        # All frequencies.
        table, bias = self.take("Conv")
        self.exact(table[:, 0].transpose(1, 2, 0), 3, 3, 64)
        self.exact(bias, 64)
        for _ in range(3):
            self.across()
            self.point()
        self.dual()
        self.dual()

        # The lowest ones.
        halves = [self.take("Conv")[0] for _ in range(2)]
        self.exact(np.concatenate(halves)[:, 0].transpose(1, 2, 0), 3, 3, 64)
        self.point()
        self.across()
        self.point()
        self.dual()
        self.dual()

        # What is known about the moment.
        self.groups(32, 96, 16)
        self.groups(32, 80, 16)
        self.groups(16, 64, 16)
        self.onwards(256)
        self.groups(16, 16, 32)

        # How much of every frequency belongs to a voice.
        self.groups(16, 32, 16)
        self.onwards(256)
        self.onwards(256)
        self.groups(16, 16, 32)
        self.groups(32, 16, 80)
        for times in (2, 2, 3):
            self.path()
            for _ in range(times):
                self.across()
            self.point()
        self.path()
        table, bias = self.take("Conv")
        self.exact(table[0, :, 0].T, 3, 64)
        self.exact(bias, 1)

        # The filter for the lowest frequencies.
        self.groups(8, 64, 32)
        self.onwards(256)
        self.onwards(256)
        self.groups(16, 32, 16)
        halves = [self.take("Conv")[0] for _ in range(2)]
        self.exact(np.concatenate(halves)[..., 0], 10, 32, 5)
        table, bias = self.take("Conv")
        self.exact(table[:, :, 0, 0], 10, 10)
        self.exact(bias, 10)
        self.groups(16, 16, 60)
        assert self.place == len(self.nodes), "something is left"
        return bytes(self.out)


def main():
    source, target = sys.argv[1:]
    weights = Writer(onnx.load(source)).run()
    with open(target, "wb") as file:
        file.write(weights)
    print(f"{len(weights)} bytes")


if __name__ == "__main__":
    main()
