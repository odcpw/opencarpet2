"""RNC ProPack decompression, based on the publicly documented file format.

https://psx-spx.consoledev.net/dev/ps1/cdr/cdromfileformats/compression/
"""
from __future__ import annotations

import struct


def crc16(data: bytes) -> int:
    crc = 0
    for byte in data:
        crc ^= byte
        for _ in range(8):
            crc = (crc >> 1) ^ (0xA001 if crc & 1 else 0)
    return crc


class _Reader:
    def __init__(self, data: bytes, method: int):
        self.data, self.method = data, method
        self.pos = self.bits = self.available = 0

    def byte(self) -> int:
        if self.pos >= len(self.data):
            raise ValueError("truncated RNC stream")
        result = self.data[self.pos]
        self.pos += 1
        return result

    def read(self, count: int) -> int:
        value = 0
        for i in range(count):
            if not self.available:
                if self.method == 1:
                    # The last word may be padded with one zero byte.
                    if self.pos >= len(self.data):
                        raise ValueError("truncated RNC bitstream")
                    self.bits = self.byte()
                    if self.pos < len(self.data):
                        self.bits |= self.byte() << 8
                    self.available = 16
                else:
                    self.bits = self.byte()
                    self.available = 8
            if self.method == 1:
                value |= (self.bits & 1) << i
                self.bits >>= 1
            else:
                value = (value << 1) | ((self.bits >> 7) & 1)
                self.bits = (self.bits << 1) & 255
            self.available -= 1
        return value

    def literals(self, count: int) -> bytes:
        if self.pos + count > len(self.data):
            raise ValueError("truncated RNC literals")
        result = self.data[self.pos:self.pos + count]
        self.pos += count
        return result


def _table(reader: _Reader):
    count = reader.read(5)
    if count > 16:
        raise ValueError("invalid RNC Huffman table size")
    depths = [reader.read(4) for _ in range(count)]
    result = {}
    code = 0
    for depth in range(1, 16):
        for symbol, length in enumerate(depths):
            if length == depth:
                if code >= 1 << depth:
                    raise ValueError("oversubscribed RNC Huffman table")
                result[(depth, code)] = symbol
                code += 1
        code <<= 1
    return result


def _symbol(reader: _Reader, table) -> int:
    code = 0
    for depth in range(1, 16):
        code = (code << 1) | reader.read(1)
        symbol = table.get((depth, code))
        if symbol is not None:
            return symbol if symbol < 2 else (1 << (symbol - 1)) + reader.read(symbol - 1)
    raise ValueError("invalid RNC Huffman code")


def _copy(out: bytearray, distance: int, count: int, limit: int):
    if distance > len(out) or len(out) + count > limit:
        raise ValueError("invalid RNC back-reference")
    for _ in range(count):
        out.append(out[-distance])


def _method1(reader: _Reader, size: int) -> bytes:
    out = bytearray()
    while len(out) < size:
        raw, distances, lengths = _table(reader), _table(reader), _table(reader)
        chunks = reader.read(16)
        if not chunks:
            raise ValueError("empty RNC chunk")
        for chunk in range(chunks):
            count = _symbol(reader, raw)
            if len(out) + count > size:
                raise ValueError("RNC literal overflow")
            out.extend(reader.literals(count))
            if len(out) == size:
                break
            if chunk + 1 < chunks:
                _copy(out, _symbol(reader, distances) + 1, _symbol(reader, lengths) + 2, size)
    return bytes(out)


def _distance(reader: _Reader) -> int:
    # Prefix tree from the method-2 distance table.
    if reader.read(1) == 0:
        high = 0
    else:
        a = reader.read(1)
        if reader.read(1) == 0:
            high = a if a else reader.read(1) + 2
        else:
            high = 4 + (a << 1) + reader.read(1)
            if reader.read(1) == 0:
                high = (high << 1) + reader.read(1)
    return (high << 8) + reader.byte() + 1


def _method2(reader: _Reader, size: int) -> bytes:
    out = bytearray()
    while len(out) < size:
        if reader.read(1) == 0:
            out.extend(reader.literals(1))
        elif reader.read(1) == 0:
            length = 4 + reader.read(1)
            if reader.read(1):
                length = (length - 1) * 2 + reader.read(1)
            if length == 9:
                count = 12 + 4 * reader.read(4)
                if len(out) + count > size:
                    raise ValueError("RNC literal overflow")
                out.extend(reader.literals(count))
            else:
                _copy(out, _distance(reader), length, size)
        elif reader.read(1) == 0:
            _copy(out, reader.byte() + 1, 2, size)
        else:
            length = 3
            if reader.read(1):
                length = reader.byte() + 8
                if length == 8:
                    if reader.read(1) == 0:
                        raise ValueError("premature RNC end marker")
                    continue
            _copy(out, _distance(reader), length, size)
    return bytes(out)


def decompress(data: bytes) -> bytes:
    """Decode one RNC stream and verify its packed and unpacked CRC-16."""
    if len(data) < 18 or data[:3] != b"RNC" or data[3] not in (1, 2):
        raise ValueError("invalid RNC header")
    size, packed_size, expected, packed_crc = struct.unpack_from(">IIHH", data, 4)
    if len(data) != packed_size + 18:
        raise ValueError("RNC packed-size mismatch")
    packed = data[18:]
    if crc16(packed) != packed_crc:
        raise ValueError("RNC packed CRC mismatch")
    reader = _Reader(packed, data[3])
    if reader.read(2):
        raise ValueError("locked or encrypted RNC stream")
    result = (_method1 if data[3] == 1 else _method2)(reader, size)
    if crc16(result) != expected:
        raise ValueError("RNC unpacked CRC mismatch")
    return result
