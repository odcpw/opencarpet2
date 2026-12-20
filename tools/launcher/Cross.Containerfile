# Extract the public SDL framework and the MinGW tools for an x86-64 build host.
FROM docker.io/library/ubuntu:24.04@sha256:b7521181b30c566b297c6b60a0a59124213353c05552c67c76285ffef2866486
RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
    7zip mingw-w64-x86-64-dev gcc-mingw-w64-x86-64-posix && rm -rf /var/lib/apt/lists/*
