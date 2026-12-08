"""Reject Bonjour imports in a portable EXE, including delay-load dependencies."""
import argparse
from pathlib import Path
import struct


def imported_dlls(path):
    data = Path(path).read_bytes()
    pe = struct.unpack_from("<I", data, 0x3C)[0]
    if data[:2] != b"MZ" or data[pe:pe + 4] != b"PE\0\0":
        raise ValueError("Not a PE executable")
    section_count = struct.unpack_from("<H", data, pe + 6)[0]
    optional_size = struct.unpack_from("<H", data, pe + 20)[0]
    optional = pe + 24
    magic = struct.unpack_from("<H", data, optional)[0]
    if magic not in (0x10B, 0x20B):
        raise ValueError("Unknown PE optional header")
    directory = optional + (112 if magic == 0x20B else 96)
    directory_count = struct.unpack_from("<I", data, directory - 4)[0]
    image_base = struct.unpack_from("<Q" if magic == 0x20B else "<I", data,
                                    optional + (24 if magic == 0x20B else 28))[0]
    headers_size = struct.unpack_from("<I", data, optional + 60)[0]
    sections = [struct.unpack_from("<IIII", data, optional + optional_size + i * 40 + 8)
                for i in range(section_count)]

    def offset(rva):
        if rva < headers_size:
            return rva
        for virtual_size, start, raw_size, raw in sections:
            if start <= rva < start + max(virtual_size, raw_size):
                if rva - start >= raw_size:
                    raise ValueError("Import points outside section data")
                return raw + rva - start
        raise ValueError(f"Unmapped import RVA {rva:x}")

    result = set()
    for index, size, name_offset in ((1, 20, 12), (13, 32, 4)):
        if directory_count <= index:
            continue
        rva, length = struct.unpack_from("<II", data, directory + index * 8)
        if not rva:
            continue
        position = offset(rva)
        limit = min(len(data), position + length)
        while position + size <= limit:
            descriptor = data[position:position + size]
            if not any(descriptor):
                break
            name = struct.unpack_from("<I", descriptor, name_offset)[0]
            if index == 13 and not struct.unpack_from("<I", descriptor)[0] & 1:
                name -= image_base
            begin = offset(name)
            end = data.index(b"\0", begin)
            result.add(data[begin:end].decode("ascii").lower())
            position += size
        else:
            raise ValueError("Unterminated import directory")
    return sorted(result)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("exe", type=Path)
    args = parser.parse_args()
    imports = imported_dlls(args.exe)
    forbidden = {"dnssd.dll", "dns_sd.dll", "libdns_sd.dll"}.intersection(imports)
    if forbidden:
        parser.error(f"Portable executable imports Bonjour: {sorted(forbidden)}")
    print(f"No Bonjour dependency in {args.exe.name}; imports: {', '.join(imports)}")
