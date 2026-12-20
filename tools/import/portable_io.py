"""Small OS adapters shared by the offline installer and its launcher."""
import errno
import os
import subprocess

WINDOWS = os.name == "nt"
EXE = ".exe" if WINDOWS else ""
NO_WINDOW = subprocess.CREATE_NO_WINDOW if WINDOWS else 0


def exclusive(file):
    """Lock for the lifetime of the open file, without blocking the UI."""
    if WINDOWS:
        import ctypes
        import msvcrt
        # The CRT can report a failed nonblocking lock with errno still zero.
        # LockFile preserves the distinction between contention and I/O errors.
        lock = ctypes.WinDLL("kernel32", use_last_error=True).LockFile
        lock.argtypes = [ctypes.c_void_p, *([ctypes.c_uint32] * 4)]
        lock.restype = ctypes.c_int
        if not lock(msvcrt.get_osfhandle(file.fileno()), 0, 0, 1, 0):
            code = ctypes.get_last_error()
            if code == 33:  # ERROR_LOCK_VIOLATION
                raise BlockingIOError("Already in use")
            raise ctypes.WinError(code)
    else:
        import fcntl
        fcntl.flock(file, fcntl.LOCK_EX | fcntl.LOCK_NB)


def sync_path(path):
    if WINDOWS and path.is_dir():
        return
    fd = os.open(path, os.O_RDWR if WINDOWS else os.O_RDONLY)
    try:
        os.fsync(fd)
    except OSError as error:
        if error.errno != errno.EINVAL or not path.is_dir():
            raise
    finally:
        os.close(fd)
