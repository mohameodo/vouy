#!/usr/bin/env python3
import hashlib
import struct
import sys

LIBRARY = "/usr/lib/libSystem.B.dylib"


def need(good, what):
    if not good:
        raise SystemExit(f"{sys.argv[1]}: {what}")


def commands(data):
    count, size = struct.unpack_from("<II", data, 16)
    at = 32
    for _ in range(count):
        kind, length = struct.unpack_from("<II", data, at)
        need(length >= 8 and at + length <= 32 + size, "a load command is cut")
        yield kind & 0x7FFFFFFF, at, length
        at += length
    need(at == 32 + size, "the load commands have another size")


def check_seal(data, at, size, text_size):
    need(at + size == len(data), "the seal is not at the end")
    magic, _, blobs = struct.unpack_from(">III", data, at)
    need(magic == 0xFADE0CC0, "no seal")
    places = dict(struct.unpack_from(">II", data, at + 12 + 8 * i) for i in range(blobs))
    book = at + places[0]
    magic, _, version, flags, first, name, _, pages, limit = struct.unpack_from(">9I", data, book)
    digest_size, kind, _, page_log = struct.unpack_from("4B", data, book + 36)
    text = struct.unpack_from(">Q", data, book + 72)[0]
    need(magic == 0xFADE0C02 and version >= 0x20400, "the seal has no code directory")
    need(flags & 2, "the seal is not ad hoc")
    need((digest_size, kind) == (32, 2), "the seal does not use SHA-256")
    need(limit == at and text == text_size, "the seal covers another part of the file")
    page = 1 << page_log
    need(pages == (limit + page - 1) // page, "the seal has another number of pages")
    for i in range(pages):
        found = hashlib.sha256(data[i * page:min(limit, (i + 1) * page)]).digest()
        need(found == data[book + first + 32 * i:book + first + 32 * (i + 1)], f"page {i} does not match the seal")
    return pages, data[book + name:data.index(b"\0", book + name)].decode()


def main():
    data = open(sys.argv[1], "rb").read()
    magic, machine, _, kind = struct.unpack_from("<IIII", data)
    need((magic, machine, kind) == (0xFEEDFACF, 0x0100000C, 2), "not a program for arm64 Macs")
    oldest = seal = entry = text_size = None
    libraries, last = [], 0
    for command, at, _ in commands(data):
        if command == 0x32:
            platform, minimum = struct.unpack_from("<II", data, at + 8)
            need(platform == 1, "not for macOS")
            oldest = f"{minimum >> 16}.{minimum >> 8 & 255}"
        elif command in (0xC, 0x18):
            name = at + struct.unpack_from("<I", data, at + 8)[0]
            libraries.append(data[name:data.index(b"\0", name)].decode())
        elif command == 0x1D:
            seal = struct.unpack_from("<II", data, at + 8)
        elif command == 0x28:
            entry = struct.unpack_from("<Q", data, at + 8)[0]
        elif command == 0x19:
            address, memory, offset, size = struct.unpack_from("<4Q", data, at + 24)
            need(offset % 16384 == 0 and address % 16384 == 0 and size <= memory and offset + size <= len(data), "a segment lies wrong")
            need(address >= last, "segments overlap")
            last = address + memory
            most, first = struct.unpack_from("<II", data, at + 56)
            need(not (most & 2 and most & 4), "a segment can be written and run")
            if data[at + 8:at + 24].rstrip(b"\0") == b"__TEXT":
                text_size = size
    need(libraries == [LIBRARY], f"needs other libraries: {libraries}")
    need(entry and text_size and entry < text_size, "no start")
    need(seal is not None, "no seal")
    pages, name = check_seal(data, *seal, text_size)
    need(oldest == sys.argv[2], f"needs macOS {oldest}, the README says {sys.argv[2]}")
    print(f"{sys.argv[1].rsplit('/', 1)[-1]}: arm64, macOS {oldest} or newer, seal of {name} right on {pages} pages")


main()
