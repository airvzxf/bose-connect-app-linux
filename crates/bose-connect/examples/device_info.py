#!/usr/bin/env python3
"""Print what a Bose device reports, through the C ABI of bose-connect.

cargo build --release -p bose-connect
python3 crates/bose-connect/examples/device_info.py AA:BB:CC:DD:EE:FF

Set BOSE_CONNECT_LIB to load libbose_connect.so from another path.
"""

import ctypes
import os
import sys
from pathlib import Path

DEFAULT_LIB = Path(__file__).parents[3] / "target/release/libbose_connect.so"


class Result(ctypes.Structure):  # pylint: disable=too-few-public-methods
    """BoseFfiResult: `rc` is 0 on success."""

    _fields_ = [("rc", ctypes.c_int32), ("message", ctypes.c_char * 512)]

    def check(self):
        """Raise RuntimeError with the library's message when `rc` is not 0."""
        if self.rc != 0:
            raise RuntimeError(f"{self.message.decode()} (code {self.rc})")


def load_library():
    """Load libbose_connect.so and declare the C signatures it uses."""
    lib = ctypes.CDLL(os.environ.get("BOSE_CONNECT_LIB", str(DEFAULT_LIB)))
    # Declare every function: ctypes assumes `int` otherwise, which cuts
    # the 64-bit handle in half.
    text = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_size_t]
    signatures = {
        "open": (ctypes.c_void_p, [ctypes.c_char_p, ctypes.POINTER(Result)]),
        "close": (None, [ctypes.c_void_p]),
        "get_firmware_version": (Result, text),
        "get_battery_level": (Result, [ctypes.c_void_p, ctypes.POINTER(ctypes.c_uint8)]),
        "get_device_status": (
            Result,
            text
            + [
                ctypes.POINTER(ctypes.c_uint8),
                ctypes.POINTER(ctypes.c_uint16),
                ctypes.POINTER(ctypes.c_uint8),
            ],
        ),
    }
    for name, (restype, argtypes) in signatures.items():
        function = getattr(lib, f"bose_connect_{name}")
        function.restype = restype
        function.argtypes = argtypes
    return lib


def main():
    """Open the device given on the command line and print what it reports."""
    if len(sys.argv) != 2:
        sys.exit("usage: device_info.py <address>")
    lib = load_library()

    error = Result()
    handle = lib.bose_connect_open(sys.argv[1].encode(), ctypes.byref(error))
    error.check()
    try:
        name = ctypes.create_string_buffer(32)
        # The last three outputs (language, auto-off, noise cancelling)
        # are optional: None is a null pointer.
        lib.bose_connect_get_device_status(handle, name, len(name), None, None, None).check()
        firmware = ctypes.create_string_buffer(32)
        lib.bose_connect_get_firmware_version(handle, firmware, len(firmware)).check()
        battery = ctypes.c_uint8()
        lib.bose_connect_get_battery_level(handle, ctypes.byref(battery)).check()
    finally:
        lib.bose_connect_close(handle)

    print(f"Name:     {name.value.decode()}")
    print(f"Firmware: {firmware.value.decode()}")
    print(f"Battery:  {battery.value}%")


if __name__ == "__main__":
    main()
