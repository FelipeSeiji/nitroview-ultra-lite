#!/bin/sh
# Alpine Linux x86-64 com musl. Extraia jpeg-9f e libXau-1.0.12 nesta pasta.
set -eu
cd "$(dirname "$0")"
(cd jpeg-9f && CFLAGS="-Os -ffunction-sections -fdata-sections" ./configure --disable-shared && make libjpeg.la)
cc -Os -ffunction-sections -fdata-sections -static -Wl,--gc-sections -s viewer.c \
  libXau-1.0.12/AuDispose.c libXau-1.0.12/AuFileName.c libXau-1.0.12/AuGetBest.c libXau-1.0.12/AuRead.c \
  -lxcb -lXdmcp -lpng16 -lz jpeg-9f/.libs/libjpeg.a -lm -o nitroview
