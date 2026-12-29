"""console.py PROBOOK.EXE PROBOOK.COM: the same program for the terminal.

A Windows program belongs either to the window system or to the console; as a window program,
`probook check` would print nothing. `probook` without an ending finds the .com file first.
"""
import struct
import sys

CONSOLE, WINDOW = 3, 2
data = bytearray(open(sys.argv[1], "rb").read())
header = struct.unpack_from("<I", data, 0x3C)[0]
at = header + 4 + 20 + 68  # "PE\0\0", file header, Subsystem in the optional header
if data[header:header + 4] != b"PE\0\0" or struct.unpack_from("<H", data, at)[0] != WINDOW:
    sys.exit(f"{sys.argv[1]} is not a window program")
struct.pack_into("<H", data, at, CONSOLE)
open(sys.argv[2], "wb").write(data)
