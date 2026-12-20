"""Pipe protocol for the standalone Rust level constructor interpreter."""
from pathlib import Path
import struct
import subprocess

from portable_io import EXE, NO_WINDOW

BINARY = Path(__file__).resolve().parents[2] / ("target/release/retail-guest" + EXE)


class Guest:
    def __init__(self, image):
        self.hooks = {}
        self.process = subprocess.Popen([BINARY], creationflags=NO_WINDOW, stdin=subprocess.PIPE, stdout=subprocess.PIPE)
        self.write(0x10000, image[0x10000:0xc0000])
        self.write(0xc0000, image[0xc0000:])

    def close(self):
        with self.process:
            if self.process.poll() is None:
                self.process.terminate()

    def send(self, op, address, value):
        self.process.stdin.write(struct.pack("<cII", op, address, value))

    def receive(self, count):
        self.process.stdin.flush()
        data = self.process.stdout.read(count)
        if len(data) != count:
            raise ValueError("The offline level constructor stopped unexpectedly")
        return data

    def read(self, address, count):
        self.send(b"R", address, count)
        return self.receive(count)

    def write(self, address, data):
        self.send(b"W", address, len(data))
        self.process.stdin.write(data)

    def stack(self, address):
        self.send(b"S", 4, address)

    def result(self, value):
        self.send(b"S", 0, value & 0xffffffff)

    def hook(self, address, callback):
        self.send(b"H", address, 0)
        self.hooks[address] = callback

    def service(self, address, function, count):
        def invoke(stack):
            resume, *args = struct.unpack("<" + "I" * (1 + count), self.read(stack, 4 + 4 * count))
            self.result(function(*args))
            self.stack(stack + 4)
            return resume
        self.hook(address, invoke)

    def run(self, pc, end):
        while pc != end:
            self.send(b"X", pc, end)
            pc, stack = struct.unpack("<II", self.receive(8))
            if pc != end:
                pc = self.hooks[pc](stack) or pc
